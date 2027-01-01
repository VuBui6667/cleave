//! Who comes to the copy without the original, and by which way: what the copy is told of that, the
//! edge, and the workers of other machines.

use std::collections::HashSet;
use std::mem;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use anyhow::{Context, Result};

use super::cross::Soon;
use super::state::known_to_the_copy;
use super::{Away, LONG, is_done, some};
use crate::clients;
use crate::cut::{Cut, step};
use crate::edge::{self, Caller};
use crate::far;
use crate::pins;
use crate::valve::{self, Flow, Given, ways};
use crate::vx;

/// How long nobody new is let in while a copy is told of the ways, at most, the first
/// time that it is tried. As a rule that takes a fifth of a second.
const TO_BE_TOLD: Duration = Duration::from_secs(3);

/// From now on the copy is reached as one machine reaches another. Everybody
/// speaks meanwhile.
pub(super) fn go_far(cut: &Cut, away: &Away, copy: &str) -> Result<()> {
    let mut within = TO_BE_TOLD;
    while !tell(cut, away, copy, within)? {
        within *= 2;
    }
    step("far");
    Ok(())
}

/// One try of that. Gives whether it was done in this time.
fn tell(cut: &Cut, away: &Away, copy: &str, within: Duration) -> Result<bool> {
    let all = ways::understand(cut.number, within)?;
    step("understands");
    let own = Given::of(cut.number)?.address;
    teach(away, copy, own, &all, &HashSet::new(), false)?;
    step("understood");
    ways::take(cut.number)
}

/// Tells a copy the ways by which it is reached, and who may come directly as well. From now on it
/// answers by them. One that is hushed speaks by its own address as soon as somebody has come.
pub(super) fn teach(
    away: &Away,
    copy: &str,
    own: Ipv4Addr,
    ways: &[(Flow, u16)],
    direct: &HashSet<Flow>,
    hushed: bool,
) -> Result<()> {
    let line = |(flow, way): &(Flow, u16)| {
        let directly = if direct.contains(flow) {
            far::DIRECTLY
        } else {
            ""
        };
        format!("{flow} {way}{directly}")
    };
    let all: Vec<String> = ways.iter().map(line).collect();
    vx::write(
        copy,
        &format!("{}/{}", away.place, far::FILE),
        &all.join("\n"),
    )?;
    let (address, own) = (away.doors.address.to_string(), own.to_string());
    let mut go = vec!["go-far", &away.place, "--address", &address, "--own", &own];
    go.extend(hushed.then_some("--hushed"));
    away.ask(copy, LONG, &go)??;
    Ok(())
}

/// What is to be at the edge.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Edge {
    pub(super) shared: bool,
    /// The original is not there.
    pub(super) alone: bool,
}

impl Edge {
    pub(super) fn of(away: &Away, has_original: bool, has_copy: bool) -> Self {
        // Who stays with his others is known at the original.
        let is_here = !away.doors.together || !has_original;
        // What the original is to become gets everybody, or nobody.
        let is_here = is_here && (away.next.is_none() || !has_original) && !away.past;
        Self {
            shared: away.shared && !away.drains && is_here && has_copy,
            alone: !has_original,
        }
    }
}

/// Says at the edge only whose the new ones are. Gives those who are led to the
/// copy.
pub(super) fn say(away: &Away, is: Edge) -> Result<Vec<Caller>> {
    let direct = away.direct.as_ref().context("it has no edge")?;
    let order = edge::Order {
        doors: direct.doors.clone(),
        shared: is.shared,
        alone: is.alone,
        to: direct.given,
        ..edge::Order::default()
    };
    let mut led = edge::order(&direct.edges, &vec![None; direct.edges.len()], order)?;
    if !direct.workers.is_empty() {
        let order = inner(away, is, &vx::machines()?, &[])?;
        led.extend(edge::order(
            &direct.workers,
            &vec![None; direct.workers.len()],
            order,
        )?);
    }
    Ok(led)
}

/// The same for the workers, with these connections that the copy has with other
/// machines.
pub(super) fn taps(machines: &[vx::One]) -> Vec<edge::Tap> {
    let taps = machines.iter().map(|one| edge::Tap {
        name: valve::tap_name("virtax-x", &one.id, &one.net),
        address: one.address,
    });
    taps.collect()
}

pub(super) fn inner(
    away: &Away,
    is: Edge,
    machines: &[vx::One],
    flows: &[&Flow],
) -> Result<edge::Order> {
    let direct = away.direct.as_ref().context("it has no edge")?;
    let copy = direct.given.context("nobody knows the copy's address")?;
    let own = flows.iter().filter(|flow| !away.is_clients(flow));
    let own = own.map(|flow| edge::Own {
        who: away.inner(flow),
        copy: SocketAddrV4::new(copy, flow.machine.port()),
    });
    let doors = away.doors.ports.iter().map(|port| edge::Door {
        known: SocketAddrV4::new(away.doors.address, *port),
        copy: SocketAddrV4::new(copy, *port),
        port: *port,
    });
    Ok(edge::Order {
        doors: doors.collect(),
        with: flows.iter().map(|flow| away.inner(flow)).collect(),
        own: own.collect(),
        shared: is.shared,
        alone: is.alone,
        taps: Some(taps(machines)),
        copy: Some(copy),
        ..edge::Order::default()
    })
}

/// Those from outside whom the copy has come to it directly from now on: those
/// of whom the valve knows, and those of whom only the copy does. May be done
/// again and again. Whoever is gone was so when the copy was asked. Gives those who are led
/// there.
pub(super) fn lead(
    cut: &Cut,
    copy: &str,
    is: Edge,
    has: &HashSet<Flow>,
    gone: Vec<Caller>,
    asked: u64,
    mut soon: Option<Soon>,
) -> Result<Vec<Caller>> {
    let mut away = &cut.work.split;
    let machines = match &mut soon {
        Some(soon) => mem::take(&mut soon.machines),
        None => vx::machines()?,
    };
    let ours: HashSet<Ipv4Addr> = machines.iter().map(|one| one.address).collect();
    if away.direct.as_ref().is_some_and(|one| one.doors.is_empty()) {
        open_doors(cut, away, copy)?;
    }
    // It may have got them just now.
    let cut = &Cut::read(cut.number)?.context("somebody else has ended it")?;
    away = &cut.work.split;
    let direct = away.direct.as_ref().context("it has no edge")?;
    let since = match &soon {
        Some(soon) => {
            soon.edges.is_there()?;
            soon.workers.is_there()?;
            None
        }
        None => Some((edge::now(&direct.edges)?, edge::now(&direct.workers)?)),
    };
    let ago = pins::now().saturating_sub(asked);
    // Who has gone already is not led anywhere: there his end was not seen, and the
    // next one who comes by the same port would be taken for him.
    let open = valve::open(cut.number)?;
    let open: HashSet<Flow> = open.into_iter().map(|(flow, _)| flow).collect();
    let mut flows = valve::standing(cut.number)?;
    flows.retain(|flow| open.contains(flow));
    if let Some(soon) = &soon {
        flows.retain(|flow| soon.told.contains(flow));
    }
    if direct.workers.is_empty() {
        flows.retain(|flow| !ours.contains(flow.peer.ip()));
    }
    let others = known_to_the_copy(away, has);
    let callers = flows.iter().chain(others);
    let (there, callers): (Vec<&Flow>, Vec<&Flow>) =
        callers.partition(|flow| ours.contains(flow.peer.ip()));
    let mut there = inner(away, is, &machines, &there);
    if let Ok(there) = &mut there {
        there.with.retain(|one| !gone.contains(one));
        there.gone.clone_from(&gone);
        there.ago = ago;
    }
    let callers = callers.into_iter();
    let callers = callers.flat_map(|flow| away.callers(flow));
    let order = edge::Order {
        doors: direct.doors.clone(),
        with: callers.filter(|one| !gone.contains(one)).collect(),
        gone,
        ago,
        shared: is.shared,
        alone: is.alone,
        to: direct.given,
        ..edge::Order::default()
    };
    if let Some(soon) = soon {
        let (mut edges, mut workers) = (soon.edges, soon.workers);
        edges.tell(&order)?;
        if !direct.workers.is_empty() {
            workers.tell(&there?)?;
        }
        let mut led = edges.told()?;
        led.extend(workers.told()?);
        return Ok(led);
    }
    if !flows.is_empty() {
        // It has to know them before anybody comes.
        let all: Vec<String> = flows.iter().map(Flow::to_string).collect();
        let file = format!("{}/{}", away.place, clients::DIRECT);
        vx::write(copy, &file, &all.join("\n"))?;
        away.ask(copy, LONG, &["may-be-direct", &away.place])??;
    }
    let (since, since_there) = since.context("nobody waits for the order")?;
    let mut led = edge::order(&direct.edges, &since, order)?;
    if !direct.workers.is_empty() {
        led.extend(edge::order(&direct.workers, &since_there, there?)?);
    }
    Ok(led)
}

/// Says how many of these need the original no more: from outside, and other machines.
/// And of how many that is not so yet, though they have been asked something, and have
/// had some time.
pub(super) fn are_direct(away: &Away, copy: &str, led: &[Caller]) -> Result<String> {
    let late = match led.len() {
        0 => vec![],
        _ => {
            let late = away.ask(copy, LONG, &["are-direct", &away.place])??;
            serde_json::from_str::<Vec<Flow>>(&late)?
        }
    };
    let is_there = |one: &Caller| *one.door.ip() == away.doors.address;
    let (there, outside): (Vec<_>, Vec<_>) = led.iter().partition(|one| is_there(one));
    let has_come = |one: &&&Caller| !late.iter().any(|flow| flow.peer == one.address);
    let [there, outside] = [there, outside].map(|all| all.iter().filter(has_come).count());
    let mut said = match (outside, there) {
        (0, 1..) => format!(
            "{} with other machines need the original no more",
            some(there)
        ),
        _ => format!("{} from outside need the original no more", some(outside)),
    };
    if outside > 0 && there > 0 {
        said += &format!(", nor {there} with other machines");
    }
    if !late.is_empty() {
        said += &format!(", and {} go on by way of it for now", late.len());
    }
    Ok(said)
}

/// Gets the copy public ports of its own, beside those of the original. Gives those that it
/// has if this is done again.
pub(super) fn doors(
    machine: &str,
    ports: &[u16],
    name: &str,
    copy: &str,
) -> Result<Vec<edge::Door>> {
    let mut doors = vec![];
    for port in vx::Port::of(machine, ports)? {
        doors.push(edge::Door {
            known: port.at,
            copy: port.beside(name, copy)?,
            port: port.port,
        });
    }
    Ok(doors)
}

/// The same, if there was none when it was made.
fn open_doors(cut: &Cut, away: &Away, copy: &str) -> Result<()> {
    let doors = doors(&cut.machine, &away.doors.ports, &cut.name, copy)?;
    step("doors");
    is_done(cut, |away| {
        if let Some(direct) = &mut away.direct {
            direct.doors = doors;
        }
    })
}
