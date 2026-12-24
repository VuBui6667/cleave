//! `cleave off`: containers leave with a copy of their machine, and what they
//! have open leaves with them.
//!
//! This side makes the copy, and tidies up. Who has the containers is decided
//! by the two halves among themselves (half.rs), and carried out by them, with
//! or without anybody here.

use std::fs::File;
use std::io::Read;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cut::{Clock, Cut, Work, step};
use crate::half::{self, Facts};
use crate::vx::{self, Machine};

const SHORT: Duration = Duration::from_millis(5);
const BREATH: Duration = Duration::from_secs(3);

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    machine: String,
    /// What leaves: compose services or containers, by name, together
    #[arg(required = true)]
    services: Vec<String>,
    /// Then move the copy to this worker, live
    #[arg(long, value_name = "WORKER")]
    to: Option<String>,
    /// What the copy is called; MACHINE-SERVICE unless given
    #[arg(long)]
    name: Option<String>,
    /// Give up, and leave everything as it was, when what leaves has stood
    /// still for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    patience: u64,
}

/// What one who comes after a crash has to know of an off.
#[derive(Serialize, Deserialize)]
pub struct Away {
    /// What the copy is called in the end.
    to_be: String,
}

struct Container {
    id: String,
    name: String,
    /// It stands still, and will in both halves.
    asleep: bool,
    service: Option<String>,
    pid: u32,
    policy: String,
    /// Whose network, processes and memory it uses.
    modes: [String; 3],
    /// Where from, and whether it may write.
    mounts: Vec<(String, bool)>,
    networks: Vec<String>,
}

impl Container {
    fn read(value: &Value) -> Result<Self> {
        let text = |at: &str| value.pointer(at).and_then(Value::as_str);
        let name = text("/Name").context("a container without a name")?;
        let name = name.trim_start_matches('/').to_owned();
        let status = text("/State/Status").unwrap_or_default();
        ensure!(
            ["running", "paused"].contains(&status),
            "container {name} is {status}"
        );
        let retries = value["HostConfig"]["RestartPolicy"]["MaximumRetryCount"].as_u64();
        let policy = match text("/HostConfig/RestartPolicy/Name") {
            None | Some("") => "no".to_owned(),
            Some("on-failure") => format!("on-failure:{}", retries.unwrap_or(0)),
            Some(other) => other.to_owned(),
        };
        let all = |at: &str| value.pointer(at).cloned().unwrap_or_default();
        let mounts = all("/Mounts");
        let networks = all("/NetworkSettings/Networks");
        Ok(Self {
            id: vx::text(value, "Id")?,
            asleep: status == "paused",
            service: value["Config"]["Labels"]["com.docker.compose.service"]
                .as_str()
                .map(str::to_owned),
            pid: u32::try_from(value["State"]["Pid"].as_u64().context("no process")?)?,
            policy,
            modes: ["NetworkMode", "PidMode", "IpcMode"]
                .map(|mode| value["HostConfig"][mode].as_str().unwrap_or("").to_owned()),
            mounts: mounts
                .as_array()
                .into_iter()
                .flatten()
                .filter(|mount| mount["Type"] != "tmpfs")
                .filter_map(|mount| {
                    let source = mount["Source"].as_str()?.trim_end_matches('/');
                    Some((source.to_owned(), mount["RW"] != false))
                })
                .collect(),
            networks: networks
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, _)| name.clone())
                .collect(),
            name,
        })
    }

    fn uses(&self, other: &Self) -> bool {
        self.modes.iter().any(|mode| {
            mode.strip_prefix("container:")
                .is_some_and(|whose| whose == other.id || whose == other.name)
        })
    }

    fn fact(&self) -> half::Container {
        half::Container {
            id: self.id.clone(),
            process: self.pid,
            policy: self.policy.clone(),
        }
    }
}

/// One path is the other, or in it.
fn overlap(one: &str, other: &str) -> bool {
    let within = |inner: &str, outer: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    within(one, other) || within(other, one)
}

/// The containers of a machine.
struct Parts {
    leave: Vec<Container>,
    stay: Vec<Container>,
    asleep: Vec<String>,
}

/// Who leaves and who stays, if they can be parted.
fn part(machine: &str, services: &[String]) -> Result<Parts> {
    let running = vx::inside(
        machine,
        "all=$(docker ps -q --no-trunc) && [ -z \"$all\" ] || docker inspect $all",
    )
    .context("asking the machine's Docker for its containers")?;
    ensure!(!running.is_empty(), "no container runs in the machine");
    let running: Vec<Value> = serde_json::from_str(&running).context("reading docker inspect")?;
    let running = running.iter().map(Container::read);
    let (asleep, mut stay): (Vec<_>, Vec<_>) = running
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .partition(|one| one.asleep);
    let mut leave: Vec<Container> = vec![];
    for service in services {
        let is = |one: &Container| one.name == *service || one.service.as_ref() == Some(service);
        let found: Vec<usize> = (0..stay.len()).filter(|at| is(&stay[*at])).collect();
        match found[..] {
            [at] => leave.push(stay.swap_remove(at)),
            [] if asleep.iter().any(is) => bail!("{service} is paused"),
            [] => bail!("no container is called {service}"),
            _ => bail!(
                "{service} has {} containers; say which, by name: {}",
                found.len(),
                found
                    .iter()
                    .map(|at| &*stay[*at].name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    for one in &leave {
        let name = &one.name;
        for (mode, what) in one.modes.iter().zip(["network", "processes", "memory"]) {
            ensure!(mode != "host", "{name} shares the machine's {what}");
        }
        for (path, _) in &one.mounts {
            ensure!(
                !path.ends_with("docker.sock"),
                "{name} talks to the machine's Docker"
            );
        }
        for other in &stay {
            ensure!(
                !one.uses(other) && !other.uses(one),
                "{name} and {} share a network, processes or memory: they can only leave together",
                other.name
            );
            for (path, writes) in &one.mounts {
                for (its, it_writes) in &other.mounts {
                    ensure!(
                        !((*writes || *it_writes) && overlap(path, its)),
                        "{name} and {} share files, {path}: they can only leave together",
                        other.name
                    );
                }
            }
        }
    }
    let mut networks: Vec<&str> = leave
        .iter()
        .flat_map(|one| one.networks.iter().map(String::as_str))
        .collect();
    networks.sort_unstable();
    networks.dedup();
    let [network] = networks[..] else {
        bail!(
            "what leaves has to be on one network, and is on {}: {}",
            networks.len(),
            networks.join(", ")
        );
    };
    let driver = vx::inside(
        machine,
        &format!("docker network inspect -f '{{{{.Driver}}}}' '{network}'"),
    )?;
    ensure!(
        driver == "bridge",
        "the network {network} is not a bridge but {driver}"
    );
    Ok(Parts {
        leave,
        stay,
        asleep: asleep.into_iter().map(|one| one.id).collect(),
    })
}

/// Where the halves keep what is theirs.
fn place(cut: &Cut) -> String {
    format!("/var/lib/cleave/{}", cut.name)
}

/// Tells a half something, and gives its answer.
fn tell(cut: &Cut, machine: &str, patience: Duration, order: &str) -> Result<String> {
    let place = place(cut);
    let program = format!("{place}/cleave");
    let patience = format!("{}s", patience.as_secs() + 1);
    let mut words = vec!["machine", "exec", "--no-terminal", "--timeout", &patience];
    words.extend([machine, "--", &program, "half", &place, order]);
    vx::run(&words)
}

pub fn off(order: &Order) -> Result<()> {
    let clock = Clock::start();
    if let Some(worker) = &order.to {
        let node = vx::json(&["node", "get", worker])
            .with_context(|| format!("there is no worker {worker}"))?;
        ensure!(node["kind"] == "worker", "{worker} is not a worker");
    }
    let machine = Machine::running(&order.machine)?;
    let parts = part(&machine.id, &order.services)?;
    let what = order.services.join(" and ");
    clock.say(format_args!(
        "{what} may leave; {} containers stay",
        parts.stay.len()
    ));
    let away = Away {
        to_be: order
            .name
            .clone()
            .unwrap_or_else(|| format!("{}-{}", machine.name, order.services.join("-"))),
    };
    let (cut, _own) = Cut::begin(&machine.id, Work::Off(away))?;
    let Work::Off(away) = &cut.work else {
        unreachable!("it was just written")
    };
    step("journal");
    let copy = match cross(order, &clock, &cut, &machine, &parts) {
        Ok(()) => finish(&cut, away, Some(&clock))?,
        // What the original has decided stands, whatever went wrong here.
        Err(error) => match settle(&cut, away)? {
            Some(copy) => {
                eprintln!("after the decision: {error:#}");
                copy
            }
            None => {
                return Err(error.context("nothing has changed: everything runs where it was"));
            }
        },
    };
    clock.say(format_args!(
        "{} is a machine of its own: {copy}",
        away.to_be
    ));
    // Started there, it would first have to bring all of its memory over, and
    // what left would stand still meanwhile.
    if let Some(worker) = &order.to {
        if *worker != machine.worker {
            vx::run(&["machine", "move", &copy, "--to", worker, "--wait"])
                .context("it stays beside the original")?;
        }
        clock.say(format_args!("it runs on {worker}"));
    }
    Ok(())
}

/// Up to the decision, and the decision.
fn cross(order: &Order, clock: &Clock, cut: &Cut, machine: &Machine, parts: &Parts) -> Result<()> {
    let id = &*machine.id;
    let long = Duration::from_secs(60);
    let mut word = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut word)?;
    let facts = |all: &[Container]| all.iter().map(Container::fact).collect();
    let facts = Facts {
        word: word.iter().map(|byte| format!("{byte:02x}")).collect(),
        address: machine.address,
        card: machine.net.clone(),
        tunnel: u32::from_be_bytes([0, word[0], word[1], word[2]]) | 1,
        patience: order.patience,
        leave: facts(&parts.leave),
        stay: facts(&parts.stay),
        asleep: parts.asleep.clone(),
    };
    vx::bring(id, &place(cut), &serde_json::to_string(&facts)?)?;
    tell(cut, id, long, "prepare")?;
    step("prepared");

    // Copies while everything runs, until the last one has little to carry.
    let capture = || -> Result<(String, Duration)> {
        let begun = Instant::now();
        let point = vx::make(&["machine", "capture", id, "--name", &cut.name])?;
        vx::run(&["point", "wait", &point])?;
        Ok((point, begun.elapsed()))
    };
    let mut before = Duration::MAX;
    let mut rounds = 0;
    loop {
        let (_, took) = capture()?;
        rounds += 1;
        if rounds == 5 || took < Duration::from_millis(500) || took > before.mul_f64(0.7) {
            break;
        }
        before = took;
    }
    clock.say(format_args!("ready, after {rounds} copies beforehand"));
    step("ready");

    let patience = Duration::from_secs(order.patience);
    let begun = Instant::now();
    tell(cut, id, patience, "still")?;
    clock.say("everything stands still");
    step("still");
    // The answer to the order comes before the machine is captured. Only when
    // the point is ready is it behind us, and the rest may go on.
    let (point, _) = capture()?;
    // An original that had given up by then runs everything, and so would its
    // copy. Before its patience is over it cannot have.
    ensure!(
        begun.elapsed() < patience,
        "making the copy took longer than {} s",
        order.patience
    );
    step("captured");
    let copy = thread::scope(|scope| -> Result<Machine> {
        let rest = scope.spawn(|| tell(cut, id, patience, "thaw"));
        let copy = machine.copy(&point, &cut.name, &machine.network);
        rest.join().expect("no panic")?;
        copy
    })?;
    clock.say(format_args!(
        "the rest goes on, and the copy {} is made",
        copy.id
    ));
    step("created");
    let stands = tell(cut, id, long, "wait")?;
    let mut stands = stands.splitn(3, ' ');
    let decision = stands.next().unwrap_or_default();
    let away = stands.next().unwrap_or("?");
    ensure!(
        decision != "home",
        "{}",
        match stands.next() {
            Some(why) => format!("the copy did not want them: {why}"),
            None => format!("the copy did not come within {} s", order.patience),
        }
    );
    step("decided");
    clock.say(format_args!(
        "what left runs in the copy; it was away for {away} ms"
    ));
    Ok(())
}

/// The machine that has what left: still under the cut's name, or already
/// under its own.
fn copy(cut: &Cut, away: &Away) -> Result<Option<String>> {
    let mut found = vx::called("machine", &cut.name)?;
    if found.is_empty() {
        found = vx::called("machine", &away.to_be)?;
    }
    Ok(found.pop())
}

/// After the decision: the copy becomes a machine of its own, whose id this
/// gives. Every step may have been done before.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<String> {
    let long = Duration::from_secs(60);
    let copy = copy(cut, away)?.context("the copy is gone")?;
    // It has heard it from the original. Should that one have died between the
    // decision and the word, it hears it from here.
    vx::until(long, SHORT, || tell(cut, &copy, long, "wake"))?;
    step("awake");
    // They have been away, and their memory comes to the copy as they ask for
    // it: for a moment nobody else is to keep the two machines busy.
    thread::sleep(BREATH);
    tell(cut, &copy, long, "part")?;
    tell(cut, &cut.machine, long, "part")?;
    if let Some(clock) = clock {
        clock.say("each half keeps the other's containers as names, paused");
    }
    // From here on it is a machine of its own, that no tidying up removes.
    let disks = vx::called("disk", &cut.name)?;
    vx::run(&["machine", "update", &copy, "--name", &away.to_be])?;
    for disk in disks {
        vx::run(&["disk", "update", &disk, "--name", &away.to_be])?;
    }
    step("named");
    cut.clean()?;
    for machine in [&copy, &cut.machine] {
        over(cut, machine)?;
    }
    cut.end()?;
    Ok(copy)
}

/// Ends a half, if there is one.
fn over(cut: &Cut, machine: &str) -> Result<()> {
    let place = place(cut);
    let end = format!(
        "[ ! -e '{place}/places' ] || '{place}/cleave' half '{place}' end; rm -rf '{place}'"
    );
    vx::inside(machine, &end)?;
    Ok(())
}

/// Finishes or undoes what is left of an off, as the original has decided or
/// now decides. Gives the copy, if they left.
pub fn settle(cut: &Cut, away: &Away) -> Result<Option<String>> {
    let long = Duration::from_secs(120);
    let place = place(cut);
    let ask =
        format!("[ ! -e '{place}/places' ] && echo home || '{place}/cleave' half '{place}' home");
    let stands = vx::until(long, Duration::from_secs(1), || {
        vx::inside(&cut.machine, &ask)
    })
    .context(
        "the original does not answer, and what it has decided is not known. When it runs again: cleave settle",
    )?;
    if stands.starts_with("moved") {
        return finish(cut, away, None).map(Some);
    }
    cut.clean()?;
    over(cut, &cut.machine)?;
    cut.end()?;
    Ok(None)
}
