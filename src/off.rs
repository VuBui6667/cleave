//! `cleave off`: containers leave with a copy of their machine, and what they
//! have open leaves with them.
//!
//! This side makes the copy, and tidies up. Who has the containers is decided
//! by the two halves among themselves (half.rs), and carried out by them, with
//! or without anybody here.

use std::fs::File;
use std::io::Read;
use std::net::Ipv4Addr;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::container;
use crate::cut::{Clock, Cut, Work, step};
use crate::half::Facts;
use crate::netlink::TUNNEL_PORT;
use crate::protocol::Decision;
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
    /// What the original is called.
    from: String,
    /// What the copy is called in the end.
    to_be: String,
}

struct Container {
    /// What its half has to know.
    is: container::Container,
    /// It stands still, and will in both halves.
    asleep: bool,
    /// Its name in the compose file.
    service: Option<String>,
    /// Whose network, processes and memory it uses.
    modes: [String; 3],
    mounts: Vec<Mount>,
    /// The networks it is on, and its address there.
    networks: Vec<(String, Option<Ipv4Addr>)>,
}

struct Mount {
    /// Where in the machine it is, and where in the container.
    source: String,
    at: String,
    writes: bool,
    /// Docker's own, in a directory of the machine.
    volume: bool,
}

impl Container {
    fn read(value: &Value) -> Result<Self> {
        let text = |at: &str| value.pointer(at).and_then(Value::as_str);
        let list = |at: &str| {
            value
                .pointer(at)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        let name = text("/Name").context("a container without a name")?;
        let name = name.trim_start_matches('/').to_owned();
        let status = text("/State/Status").unwrap_or_default();
        ensure!(
            ["running", "paused"].contains(&status),
            "the container {name} is {status}"
        );
        let retries = value["HostConfig"]["RestartPolicy"]["MaximumRetryCount"].as_u64();
        let policy = match text("/HostConfig/RestartPolicy/Name") {
            None | Some("") => "no".to_owned(),
            Some("on-failure") => format!("on-failure:{}", retries.unwrap_or(0)),
            Some(other) => other.to_owned(),
        };
        let mounts = list("/Mounts").filter(|mount| mount["Type"] != "tmpfs");
        let ports = value.pointer("/NetworkSettings/Ports");
        let ports = ports.and_then(Value::as_object).into_iter().flatten();
        let ports = ports.filter_map(|(port, _)| port.strip_suffix("/tcp")?.parse().ok());
        let networks = value.pointer("/NetworkSettings/Networks");
        let networks = networks.and_then(Value::as_object).into_iter().flatten();
        let labels = &value["Config"]["Labels"];
        let service = labels["com.docker.compose.service"].as_str();
        // What Docker starts is a path, or is looked for as in a shell.
        let program = Path::new(text("/Path").unwrap_or_default());
        let mut all = list("/Config/Env").filter_map(|one| one.as_str()?.strip_prefix("PATH="));
        let all = all
            .next_back()
            .unwrap_or("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
        let programs = if program.components().count() > 1 {
            let from = text("/Config/WorkingDir").filter(|from| !from.is_empty());
            vec![Path::new(from.unwrap_or("/")).join(program)]
        } else {
            all.split(':')
                .map(|at| Path::new(at).join(program))
                .collect()
        };
        Ok(Self {
            is: container::Container {
                id: vx::text(value, "Id")?,
                process: u32::try_from(value["State"]["Pid"].as_u64().context("no process")?)?,
                known_as: name.clone(),
                name,
                policy,
                programs,
                volumes: vec![],
                address: None,
                ports: ports.collect(),
            },
            asleep: status == "paused",
            service: service.map(str::to_owned),
            modes: ["NetworkMode", "PidMode", "IpcMode"]
                .map(|mode| value["HostConfig"][mode].as_str().unwrap_or("").to_owned()),
            mounts: mounts
                .filter_map(|mount| {
                    Some(Mount {
                        source: mount["Source"].as_str()?.trim_end_matches('/').to_owned(),
                        at: mount["Destination"].as_str()?.to_owned(),
                        writes: mount["RW"] != false,
                        volume: mount["Type"] == "volume" && mount["Driver"] == "local",
                    })
                })
                .collect(),
            networks: networks
                .map(|(name, on)| {
                    let own = on["IPAddress"].as_str().and_then(|own| own.parse().ok());
                    (name.clone(), own)
                })
                .collect(),
        })
    }

    fn uses(&self, other: &Self) -> bool {
        self.modes.iter().any(|mode| {
            mode.strip_prefix("container:")
                .is_some_and(|whose| whose == other.is.id || whose == other.is.name)
        })
    }

    /// Whether both use the same files, and one of them may write.
    fn shares(&self, other: &Self) -> Option<&str> {
        let all = self
            .mounts
            .iter()
            .flat_map(|one| other.mounts.iter().map(move |its| (one, its)));
        all.filter(|(one, its)| one.writes || its.writes)
            .find(|(one, its)| overlap(&one.source, &its.source))
            .map(|(one, _)| &*one.source)
    }

    /// What its half has to know, among these that live on elsewhere. The
    /// network is that of those that leave, and `all` are all that there are.
    fn fact(&self, others: &[&[Self]], network: &str, all: &[&[Self]]) -> container::Container {
        let used = |volume: &Mount| {
            let mut mounts = others
                .iter()
                .copied()
                .flatten()
                .flat_map(|other| &other.mounts);
            mounts.any(|its| overlap(&its.source, &volume.source))
        };
        let volumes = self
            .mounts
            .iter()
            .filter(|mount| mount.volume && !used(mount));
        let volumes = volumes.map(|volume| container::Volume {
            source: volume.source.clone().into(),
            at: volume.at.clone().into(),
        });
        // One in the network of another has no name of its own there.
        let host = self.modes[0].strip_prefix("container:").and_then(|host| {
            let mut all = all.iter().copied().flatten();
            all.find(|other| other.is.id == host || other.is.name == host)
        });
        let on = self.networks.iter().find(|(name, _)| name == network);
        container::Container {
            volumes: volumes.collect(),
            address: on.and_then(|(_, own)| *own),
            known_as: host.map_or(&self.is.name, |host| &host.is.name).clone(),
            ..self.is.clone()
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
    asleep: Vec<Container>,
    /// The network of those that leave, and the addresses that are taken there.
    network: String,
    taken: Vec<Ipv4Addr>,
}

/// Who leaves and who stays, if they can be parted.
fn part(machine: &str, services: &[String]) -> Result<Parts> {
    // Some may end while they are asked for.
    let running = vx::inside(
        machine,
        "all=$(docker ps -q --no-trunc) || exit; [ -z \"$all\" ] || docker inspect -f '{{json .}}' $all || :",
    )
    .context("asking the machine's Docker for its containers")?;
    let running: Vec<Value> = running
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .context("reading docker inspect")?;
    let running = running
        .iter()
        .filter(|one| one["State"]["Status"] != "exited");
    let (asleep, mut stay): (Vec<_>, Vec<_>) = running
        .map(Container::read)
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .partition(|one| one.asleep);
    let mut leave: Vec<Container> = vec![];
    for service in services {
        let is = |one: &Container| one.is.name == *service || one.service.as_ref() == Some(service);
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
                    .map(|at| &*stay[*at].is.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    for one in &leave {
        let name = &one.is.name;
        for (mode, what) in one.modes.iter().zip(["network", "processes", "memory"]) {
            ensure!(mode != "host", "{name} shares the machine's {what}");
        }
        ensure!(
            !one.mounts
                .iter()
                .any(|mount| mount.source.ends_with("docker.sock")),
            "{name} talks to the machine's Docker"
        );
        for other in &stay {
            ensure!(
                !one.uses(other) && !other.uses(one),
                "{name} and {} share a network, processes or memory: they can only leave together",
                other.is.name
            );
            if let Some(path) = one.shares(other) {
                bail!(
                    "{name} and {} share files, {path}: they can only leave together",
                    other.is.name
                );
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
    let is = vx::inside(
        machine,
        &format!("docker network inspect -f '{{{{.Driver}}}} {{{{.Internal}}}}' '{network}'"),
    )?;
    let (driver, internal) = is.split_once(' ').context("Docker says something else")?;
    ensure!(
        driver == "bridge",
        "the network {network} is not a bridge but {driver}"
    );
    // Afterwards each of the two asks for the other by its name, and through
    // the machine.
    ensure!(
        internal == "false",
        "the network {network} is internal: once the two machines have parted nobody on it would \
         reach the other one"
    );
    ensure!(
        network != "bridge",
        "the network {network} is Docker's default one, where nobody is found by name: once the \
         two machines have parted nobody on it would be found. On a network of their own \
         (`docker network create`) they may leave"
    );
    let network = network.to_owned();
    // Docker starts them in this order: nobody before the one whose network it
    // uses.
    for all in [&mut leave, &mut stay] {
        all.sort_by_key(|one| one.modes[0].starts_with("container:"));
    }
    let all = leave.iter().chain(&stay).chain(&asleep);
    let taken = all.flat_map(|one| &one.networks);
    let taken = taken.filter(|(name, _)| *name == network);
    Ok(Parts {
        taken: taken.filter_map(|(_, own)| *own).collect(),
        network,
        leave,
        stay,
        asleep,
    })
}

/// Where the halves keep what is theirs.
fn place(cut: &Cut) -> String {
    format!("/var/lib/cleave/{}", cut.name)
}

/// Tells a half something, and gives its answer.
fn tell(cut: &Cut, machine: &str, patience: Duration, order: &str) -> Result<String> {
    let place = place(cut);
    vx::ask(machine, &place, patience, &["half", &place, order])?
}

pub fn off(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let machine = Machine::running(&order.machine)?;
    if let Some(worker) = &order.to {
        let node = vx::json(&["node", "get", worker])
            .with_context(|| format!("there is no worker {worker}"))?;
        ensure!(node["kind"] == "worker", "{worker} is not a worker");
    }
    let parts = part(&machine.id, &order.services)?;
    let what = order.services.join(" and ");
    clock.say(format_args!(
        "{what} may leave; {}",
        match parts.stay.len() {
            1 => "1 container stays".into(),
            n => format!("{n} containers stay"),
        }
    ));
    let away = Away {
        from: machine.name.clone(),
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
        Ok(to) => finish(&cut, away, to, Some(&clock))?,
        // What the original has decided stands, whatever went wrong here.
        Err(error) => match settle(&cut, away) {
            Ok(Some(copy)) => {
                note!("after the decision: {error:#}");
                copy
            }
            Ok(None) => {
                return Err(error.context("nothing has changed: everything runs where it was"));
            }
            Err(open) => return Err(error.context(cut.stays_open(&open))),
        },
    };
    clock.say(format_args!(
        "{} is a machine of its own: {copy}",
        away.to_be
    ));
    say!(
        "            A tunnel joins the two for what is open between them, until one of them starts \
         again or you say `cleave part {}`. Then new connections are led from one to the other, \
         and {} speaks to the outside by itself, once it may: vx machine egress {copy} {} --all",
        away.from,
        away.to_be,
        machine.net
    );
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

/// Up to the decision, and the decision: the address where they are now.
fn cross(
    order: &Order,
    clock: &Clock,
    cut: &Cut,
    machine: &Machine,
    parts: &Parts,
) -> Result<Ipv4Addr> {
    let id = &*machine.id;
    let long = Duration::from_secs(60);
    let mut word = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut word)?;
    let (leave, stay, asleep) = (&*parts.leave, &*parts.stay, &*parts.asleep);
    let all = [leave, stay, asleep];
    let facts = |some: &[Container], others: &[&[Container]]| {
        let fact = |one: &Container| one.fact(others, &parts.network, &all);
        some.iter().map(fact).collect()
    };
    let facts = Facts {
        word: word.iter().map(|byte| format!("{byte:02x}")).collect(),
        address: machine.address,
        card: machine.net.clone(),
        tunnel: u32::from_be_bytes([0, word[0], word[1], word[2]]) | 1,
        patience: order.patience,
        leave: facts(leave, &[stay, asleep]),
        stay: facts(stay, &[leave]),
        asleep: facts(asleep, &[leave]),
        network: parts.network.clone(),
        taken: parts.taken.clone(),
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
    let copies = if rounds == 1 { "copy" } else { "copies" };
    clock.say(format_args!("ready, after {rounds} {copies} beforehand"));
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
    // The original listens to nobody else.
    let stands = tell(cut, id, patience + long, &format!("wait {}", copy.address))?;
    let mut stands = stands.splitn(3, ' ');
    let decision = stands.next().unwrap_or_default().parse()?;
    let away = stands.next().unwrap_or("?");
    let Decision::Moved(to) = decision else {
        match stands.next() {
            Some(why) => bail!("the copy did not want them: {why}"),
            None => bail!(
                "the copy was not heard within {} s. Is there a firewall in the machine? \
                 The two speak over UDP port {TUNNEL_PORT}",
                order.patience
            ),
        }
    };
    step("decided");
    clock.say(format_args!(
        "what left runs in the copy; it was away for {away} ms"
    ));
    Ok(to)
}

/// The machine at this address, which has what left: still under the cut's
/// name, or already under its own.
fn copy(cut: &Cut, away: &Away, to: Ipv4Addr) -> Result<String> {
    for name in [&cut.name, &away.to_be] {
        for id in vx::called("machine", name)? {
            if Machine::running(&id).is_ok_and(|one| one.address == to) {
                return Ok(id);
            }
        }
    }
    bail!("the copy does not run: the machine at {to}, which has what left")
}

/// After the decision: the copy becomes a machine of its own, whose id this
/// gives. Every step may have been done before.
fn finish(cut: &Cut, away: &Away, to: Ipv4Addr, clock: Option<&Clock>) -> Result<String> {
    let long = Duration::from_secs(60);
    let copy = copy(cut, away, to)?;
    // It has heard it from the original. Should that one have died between the
    // decision and the word, it hears it from here.
    vx::until(long, SHORT, || tell(cut, &copy, long, "wake"))?;
    step("awake");
    // They have been away, and their memory comes to the copy as they ask for
    // it: for a moment nobody else is to keep the two machines busy.
    thread::sleep(BREATH);
    for (machine, name, other) in [
        (&copy, &away.to_be, &away.from),
        (&cut.machine, &away.from, &away.to_be),
    ] {
        let kept = tell(cut, machine, long, &format!("keep {other}"))?;
        for note in kept.lines().skip(1) {
            note!("in {name}: {note}");
        }
    }
    if let Some(clock) = clock {
        clock.say("each half keeps paused placeholders for the other's containers");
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
        tell(cut, machine, long, "join")?;
    }
    step("joined");
    cut.end()?;
    Ok(copy)
}

/// Ends the original's half when nobody has left, if there is one.
fn over(cut: &Cut, machine: &str) -> Result<()> {
    let place = place(cut);
    let end = format!(
        "[ ! -e '{place}/places' ] || '{place}/cleave' half '{place}' end || exit; rm -rf '{place}'"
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
    let decision = stands.split(' ').next().unwrap_or_default().parse()?;
    if let Decision::Moved(to) = decision {
        return finish(cut, away, to, None).map(Some);
    }
    cut.clean()?;
    over(cut, &cut.machine)?;
    cut.end()?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_and_what_is_in_it_are_not_two() {
        assert!(
            overlap("/srv", "/srv") && overlap("/srv", "/srv/db") && overlap("/srv/db", "/srv")
        );
        assert!(!overlap("/srv", "/srv2") && !overlap("/srv/a", "/srv/b"));
    }
}
