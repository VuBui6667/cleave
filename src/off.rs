//! `cleave off`: containers leave with a copy of their machine, and what they
//! have open leaves with them.
//!
//! What happens inside the two halves is in half.sh, which runs in both. This
//! side makes the copy and asks the original for its decision; whichever way
//! that goes, the halves carry it out without being told.

use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cut::{Clock, Cut, Work, step};
use crate::vx::{self, Machine};

const HALF: &str = include_str!("half.sh");
const SHORT: Duration = Duration::from_millis(5);

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    machine: String,
    /// What leaves: compose services or containers, by name, together
    #[arg(required = true)]
    services: Vec<String>,
    /// Start the copy on this worker, and not beside the original
    #[arg(long)]
    on: Option<String>,
    /// What the copy is called; MACHINE-SERVICE unless given
    #[arg(long)]
    name: Option<String>,
    /// Give up, and leave everything as it was, when what leaves has stood
    /// still for this many seconds
    #[arg(long, default_value_t = 10)]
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
    service: Option<String>,
    pid: u64,
    policy: String,
    /// Whose network, processes and memory it uses.
    modes: [String; 3],
    /// Where from, and whether it may write.
    mounts: Vec<(String, bool)>,
    /// Name and address.
    networks: Vec<(String, String)>,
}

impl Container {
    fn read(value: &Value) -> Result<Self> {
        let text = |at: &str| value.pointer(at).and_then(Value::as_str);
        let name = text("/Name").context("a container without a name")?;
        let name = name.trim_start_matches('/').to_owned();
        let status = text("/State/Status").unwrap_or_default();
        ensure!(status == "running", "container {name} is {status}");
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
            service: value["Config"]["Labels"]["com.docker.compose.service"]
                .as_str()
                .map(str::to_owned),
            pid: value["State"]["Pid"].as_u64().context("no process")?,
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
                .map(|(name, end)| {
                    let address = end["IPAddress"].as_str().unwrap_or_default();
                    (name.clone(), address.to_owned())
                })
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

    fn fact(&self) -> String {
        format!("{}:{}:{}", self.id, self.pid, self.policy)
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

/// The containers that leave and those that stay, if they can be parted.
fn part(machine: &str, services: &[String]) -> Result<(Vec<Container>, Vec<Container>)> {
    let running = vx::inside(
        machine,
        "all=$(docker ps -q --no-trunc) && [ -z \"$all\" ] || docker inspect $all",
    )
    .context("asking the machine's Docker for its containers")?;
    ensure!(!running.is_empty(), "no container runs in the machine");
    let running: Vec<Value> = serde_json::from_str(&running).context("reading docker inspect")?;
    let mut stay = running
        .iter()
        .map(Container::read)
        .collect::<Result<Vec<_>>>()?;
    let mut leave: Vec<Container> = vec![];
    for service in services {
        let is = |one: &Container| one.name == *service || one.service.as_ref() == Some(service);
        let found: Vec<usize> = (0..stay.len()).filter(|at| is(&stay[*at])).collect();
        match found[..] {
            [at] => leave.push(stay.swap_remove(at)),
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
        .flat_map(|one| one.networks.iter().map(|(name, _)| &**name))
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
    Ok((leave, stay))
}

/// Where the halves keep what is theirs.
fn place(cut: &Cut) -> String {
    format!("/var/lib/cleave/{}", cut.name)
}

/// Runs a function of half.sh.
fn half(cut: &Cut, machine: &str, patience: Duration, words: &[&str]) -> Result<String> {
    let script = format!("{}/half", place(cut));
    let patience = format!("{}s", patience.as_secs() + 1);
    let mut all = vec!["machine", "exec", "--no-terminal", "--timeout", &patience];
    all.extend([machine, "--", "sh", &script]);
    all.extend(words);
    vx::run(&all)
}

pub fn off(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let machine = Machine::running(&order.machine)?;
    let (leave, stay) = part(&machine.id, &order.services)?;
    let what = order.services.join(" and ");
    clock.say(format_args!(
        "{what} may leave; {} containers stay",
        stay.len()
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
    match cross(order, &clock, &cut, &machine, &leave, &stay) {
        Ok(()) => finish(&cut, away, Some(&clock)),
        // What the original has decided stands, whatever went wrong here.
        Err(error) => match settle(&cut, away)? {
            true => {
                eprintln!("after the decision: {error:#}");
                clock.say(format_args!("{what} runs in {}", away.to_be));
                Ok(())
            }
            false => Err(error.context("nothing has changed: everything runs where it was")),
        },
    }
}

/// Up to the decision, and the decision.
fn cross(
    order: &Order,
    clock: &Clock,
    cut: &Cut,
    machine: &Machine,
    leave: &[Container],
    stay: &[Container],
) -> Result<()> {
    let id = &*machine.id;
    let long = Duration::from_secs(60);
    let list = |all: &[Container]| {
        all.iter()
            .map(Container::fact)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let number = cut.name.rsplit('-').next().unwrap_or_default();
    let vni = number.parse::<u64>()? & 0xff_ffff | 1;
    let first = leave
        .iter()
        .flat_map(|one| &one.networks)
        .map(|(_, address)| &**address)
        .next()
        .unwrap_or_default();
    let facts = format!(
        "ADDRESS='{}' CARD='{}' TUNNEL='cleave-{vni:x}' VNI={vni} PATIENCE={} FIRST='{first}'\n\
         LEAVE='{}'\nSTAY='{}'\n",
        machine.address,
        machine.net,
        order.patience,
        list(leave),
        list(stay)
    );
    vx::run(&[
        "machine",
        "exec",
        "--no-terminal",
        id,
        "--",
        "sh",
        "-c",
        "mkdir -p \"$0\" && printf %s \"$1\" >\"$0/half\" && printf %s \"$2\" >\"$0/facts\"",
        &place(cut),
        HALF,
        &facts,
    ])?;
    half(cut, id, long, &["prepare"])?;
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
    half(cut, id, patience, &["still"])?;
    clock.say("everything stands still");
    step("still");
    // The answer to the order comes before the machine is captured. Only when
    // the point is ready is it behind us, and the rest may go on.
    let (point, _) = capture()?;
    step("captured");
    let left = || patience.saturating_sub(begun.elapsed());
    let copy = thread::scope(|scope| -> Result<Machine> {
        let rest = scope.spawn(|| half(cut, id, patience, &["thaw"]).map(|_| begun.elapsed()));
        let worker = order.on.as_ref().unwrap_or(&machine.worker);
        let copy = machine.copy(&point, &cut.name, &machine.network, worker);
        let rest = rest.join().expect("no panic")?;
        clock.say(format_args!(
            "the rest goes on, after {} ms",
            rest.as_millis()
        ));
        copy
    })?;
    clock.say(format_args!("the copy {} is made", copy.id));
    step("created");
    // It arrives by itself; this waits until it has.
    vx::until(left(), SHORT, || half(cut, &copy.id, left(), &["arrived"]))
        .context("the copy is not ready")?;
    step("arrived");
    let stands = half(
        cut,
        id,
        long,
        &["decide", &format!("moved-{}", copy.address)],
    )?;
    ensure!(
        stands.starts_with("moved"),
        "it took too long: the original has gone on by itself"
    );
    step("decided");
    clock.say(format_args!(
        "decided: they are the copy's, after {} ms",
        begun.elapsed().as_millis()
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

/// After the decision. Every step may have been done before.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    let long = Duration::from_secs(60);
    let copy = copy(cut, away)?.context("the copy is gone")?;
    // It wakes when it hears the original. Should no frame have come yet, the
    // decision is known here too.
    vx::until(long, SHORT, || half(cut, &copy, long, &["wake"]))?;
    if let Some(clock) = clock {
        clock.say("they run in the copy");
    }
    step("awake");
    half(cut, &copy, long, &["alone"])?;
    half(cut, &cut.machine, long, &["left"])?;
    // From here on it is a machine of its own, that no tidying up removes.
    let disks = vx::called("disk", &cut.name)?;
    vx::run(&["machine", "update", &copy, "--name", &away.to_be])?;
    for disk in disks {
        vx::run(&["disk", "update", &disk, "--name", &away.to_be])?;
    }
    step("named");
    cut.clean()?;
    for machine in [&copy, &cut.machine] {
        vx::inside(machine, &format!("rm -rf '{}'", place(cut)))?;
    }
    cut.end()?;
    if let Some(clock) = clock {
        clock.say(format_args!("{} is a machine of its own", away.to_be));
    }
    Ok(())
}

/// Finishes or undoes what is left of an off, as the original has decided or
/// now decides. Says whether they left.
pub fn settle(cut: &Cut, away: &Away) -> Result<bool> {
    let long = Duration::from_secs(120);
    let place = place(cut);
    let ask = |words: &str| {
        vx::inside(
            &cut.machine,
            &format!("[ ! -e '{place}/places' ] && echo home || sh '{place}/half' {words}"),
        )
    };
    let mut stands = vx::until(long, Duration::from_secs(1), || ask("decide home")).context(
        "the original does not answer, and what it has decided is not known. When it runs again: cleave settle",
    )?;
    if stands == "restarted" {
        // Nothing was written before the machine went down, or it was lost.
        // The copy knows whether it ever heard of a decision; if not, it
        // never will, and has to go before the original may go on.
        stands = "home".to_owned();
        for copy in vx::called("machine", &cut.name)? {
            if vx::inside(&copy, &format!("[ -e '{place}/awake' ] && echo awake || :"))? == "awake"
            {
                stands = format!("moved-{}", Machine::running(&copy)?.address);
            } else {
                vx::run(&["machine", "stop", &copy])?;
                vx::run(&["machine", "wait", &copy, "stopped"])?;
            }
        }
        stands = ask(&format!("obey {stands}"))?;
    }
    if stands.starts_with("moved") {
        finish(cut, away, None)?;
        return Ok(true);
    }
    cut.clean()?;
    vx::inside(&cut.machine, &format!("rm -rf '{place}'"))?;
    cut.end()?;
    Ok(false)
}
