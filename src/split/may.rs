//! Whether a machine may divide, and who has to have his answer first.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail, ensure};

use super::{A_WHILE, Away, Order, SHORT, some};
use crate::clients::{Chosen, Server, Talk};
use crate::cut::{self, Clock, Cut, step};
use crate::edge;
use crate::replace;
use crate::sockets::Last;
use crate::valve::{self, Flow, Until};
use crate::vx;

/// Says what follows from it that there are two of the servers, or refuses.
pub(super) fn may_divide(
    order: &Order,
    clock: &Clock,
    chosen: &Chosen,
    is_whole: bool,
) -> Result<()> {
    if chosen.leave.is_empty() && !is_whole {
        match chosen.all {
            0 => bail!("nobody is connected to that port"),
            _ if !order.who.peer.is_empty() => bail!("that client is not connected"),
            all if order.who.together => bail!(
                "{} of the addresses that {} come from is none",
                order.who.take,
                some(all)
            ),
            all => bail!("{} of {} is nobody", order.who.take, some(all)),
        }
    }
    clock.say(format_args!(
        "{} of {} may leave",
        chosen.leave.len(),
        some(chosen.all)
    ));
    may_have_its_own(order, chosen)?;
    for server in &chosen.servers {
        let who = format!("{} (process {})", server.name, server.process);
        for (what, all) in [("writes", &server.writes), ("adds to", &server.adds)] {
            if !all.is_empty() {
                let all = all.join(", ");
                note!("{who} {what} {all}: each machine has its own from now on");
            }
        }
        if !server.keeps.is_empty() {
            let keeps = server.keeps.join(", ");
            note!("{who} is itself connected to {keeps}: that goes along, as it is");
        }
        if !server.asks.is_empty() {
            let asks = server.asks.join(", ");
            note!("{who} is itself connected to {asks}: the copy has to connect again");
            match order.finish(&chosen.servers) {
                Some(limit) => note!(
                    "so that nothing is done twice there everybody has his answer first, within {} s",
                    limit.as_secs()
                ),
                None => note!("what is under way there may be done twice, by each of the two"),
            }
        }
    }
    if !chosen.others.is_empty() {
        let others: Vec<&str> = chosen.others.iter().map(String::as_str).collect();
        note!(
            "{} in this machine write files as well: each machine has its own from now on",
            others.join(", ")
        );
    }
    Ok(())
}

/// Refuses if a server writes files, unless it was said that this is right.
pub(super) fn may_have_its_own(order: &Order, chosen: &Chosen) -> Result<()> {
    let writes = chosen.servers.iter().find(|one| !one.writes.is_empty());
    if let Some(server) = writes.filter(|_| !order.apart) {
        bail!(
            "{} (process {}) writes {}: from then on each of the two machines would have its own, \
             and neither would know what the other writes. If that is as it should be: --apart",
            server.name,
            server.process,
            server.writes.join(", ")
        );
    }
    Ok(())
}

/// Refuses if somebody is connected by a port that nobody has named: he does not leave,
/// and would be cut off when the original is stopped.
pub(super) fn may_stop(order: &Order, chosen: &Chosen) -> Result<()> {
    let mut all = chosen.elsewhere.clone();
    all.retain(|flow| !order.without.contains(&flow.machine.port()));
    if all.is_empty() {
        return Ok(());
    }
    let ports: BTreeSet<u16> = all.iter().map(|flow| flow.machine.port()).collect();
    let ports: Vec<String> = ports.iter().map(u16::to_string).collect();
    let ports = ports.join(",");
    bail!(
        "somebody is connected by another port, and would be cut off when the original is stopped: \
         {} (port {ports}). Name it as well, --port {},{ports}, or say --without {ports} if nobody \
         there has to be kept",
        replace::names(&all),
        order
            .port
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// Refuses if another machine that goes along is itself about to be somewhere else, or is
/// where nobody leads it to the copy: it would get there by the original's tap, and
/// Virtax may start that one on another worker.
pub(super) fn may_go_along(away: &Away, chosen: &Chosen, own: u32) -> Result<Unled> {
    let of = |server: &Server| -> Vec<Ipv4Addr> {
        let peers = server.keeps.iter();
        let peers = peers.filter_map(|peer| peer.parse::<SocketAddrV4>().ok());
        peers.map(|peer| *peer.ip()).collect()
    };
    let mut peers: HashSet<Ipv4Addr> = chosen.servers.iter().flat_map(of).collect();
    peers.extend(chosen.leave.iter().map(|flow| *flow.peer.ip()));
    let unled = Unled::of(away)?;
    unled.may_be(&peers)?;
    for cut in cut::all().filter(|cut| cut.number != own) {
        let away = &cut.work.split;
        let given = away.direct.as_ref().and_then(|direct| direct.given);
        ensure!(
            !peers.contains(&away.doors.address) && given.is_none_or(|copy| !peers.contains(&copy)),
            "it is connected to {}, which is itself divided just now: `cleave drain {}` ends that",
            cut.machine,
            cut.number
        );
    }
    Ok(unled)
}

/// The machines on workers that nobody has named, by address: each one's worker, and its
/// name.
#[derive(Default)]
pub(super) struct Unled(BTreeMap<Ipv4Addr, (String, String)>);

impl Unled {
    pub(super) fn of(away: &Away) -> Result<Self> {
        let workers = away.direct.iter().flat_map(|direct| &direct.workers);
        let workers: Vec<&edge::Node> = workers.collect();
        let mut nodes = vx::nodes()?;
        nodes.retain(|node| workers.iter().any(|one| one.is_at(node.address)));
        let mut machines = vx::machines()?;
        machines.retain(|one| !nodes.iter().any(|node| node.name == one.worker));
        let machines = machines.into_iter();
        let all = machines.map(|one| (one.address, (one.worker, one.name)));
        Ok(Self(all.collect()))
    }

    pub(super) fn may_be(&self, peers: &HashSet<Ipv4Addr>) -> Result<()> {
        let mut there: Vec<_> = peers.iter().filter_map(|peer| self.0.get(peer)).collect();
        if there.is_empty() {
            return Ok(());
        }
        there.sort();
        there.dedup();
        let all = there
            .iter()
            .map(|(worker, name)| format!("{name} on {worker}"));
        let all: Vec<String> = all.collect();
        let workers: BTreeSet<&str> = there.iter().map(|(worker, _)| &**worker).collect();
        let words = workers.iter();
        let words = words.map(|worker| format!("--worker \"ssh {worker}\""));
        let words: Vec<String> = words.collect();
        bail!(
            "{}: connected to this machine, and nobody would lead them to the copy. Say how to run \
             something as root on their worker, such as {}",
            all.join(", "),
            words.join(" ")
        )
    }

    /// Refuses if one of these is with such a machine.
    pub(super) fn may_go_along(&self, flows: &[Flow]) -> Result<()> {
        self.may_be(&flows.iter().map(|flow| *flow.peer.ip()).collect())
    }
}

/// Has the servers answer whoever has asked them something, while nobody may ask
/// anything new. So nothing is in the middle of its work when the machine is
/// copied, and nothing is done by both of the two. The machine has been listened
/// to since then, and is until then. Says until when nobody may ask.
pub(super) fn finish(
    clock: &Clock,
    cut: &Cut,
    (since, listens): (Instant, Until),
    limit: Duration,
    end: Duration,
) -> Result<Until> {
    let away = &cut.work.split;
    // Whatever is done within the limit has begun by now while somebody listened,
    // or has ended.
    thread::sleep(limit.saturating_sub(since.elapsed()));
    let begun = Instant::now();
    let shut = valve::ask_later(&away.doors, limit + A_WHILE + end)?;
    step("asked");
    let is_client = |flow: &Flow| away.doors.ports.contains(&flow.machine.port());
    loop {
        let heard = valve::heard(away.doors.address, listens)?;
        let is_late = begun.elapsed() >= limit;
        // Inside is looked once nobody waits as far as one can hear from here.
        // Of who goes one hears no more whether anybody owes him an answer.
        let mut clients = heard.iter().filter(|(flow, _)| is_client(flow));
        if is_late || clients.all(|(_, one)| one.is_ours || one.is_over) {
            let talks = away.ask_of(&cut.machine, A_WHILE * 5, &["talks"])??;
            let mut waits: Vec<Talk> = serde_json::from_str(&talks)?;
            let heard = valve::heard(away.doors.address, listens)?;
            let mut unsure = vec![];
            waits.retain(|one| match (one.last, heard.get(&one.flow)) {
                (Last::Unread, _) => true,
                // The server gets no more from there, and has not looked.
                (Last::Left, _) => one.is_client,
                (_, Some(heard)) => heard.is_ours != one.is_client,
                (Last::Own, None) => !one.is_client,
                (Last::Other, None) => one.is_client,
                // It has been silent for longer than anybody is waited for.
                (Last::Both, None) => {
                    unsure.push(one.flow);
                    false
                }
                (Last::Nobody, None) => false,
            });
            if waits.is_empty() {
                if !unsure.is_empty() {
                    note!(
                        "who has spoken last cannot be told of these, who have been silent since \
                         before that: {}. If the server still works on something for one of them, \
                         or waits for something from there, both will do it",
                        replace::names(&unsure)
                    );
                }
                break;
            }
            if is_late {
                return Err(have_no_answer(&waits, limit));
            }
        }
        thread::sleep(SHORT);
    }
    let took = begun.elapsed();
    ensure!(took < limit + A_WHILE, "the machine was too slow to say so");
    clock.say(format_args!(
        "everybody has his answer, and may ask again in a moment: that took {} ms",
        took.as_millis()
    ));
    step("finished");
    Ok(shut)
}

fn have_no_answer(waits: &[Talk], limit: Duration) -> anyhow::Error {
    let of = |is_client| {
        let all = waits.iter().filter(move |one| one.is_client == is_client);
        replace::names(all.map(|one| &one.flow))
    };
    let after = limit.as_secs();
    let who = match waits.iter().any(|one| one.is_client) {
        true => format!("these have no answer yet: {}", of(true)),
        false => format!("the server itself has none from {}", of(false)),
    };
    anyhow!(
        "after {after} s {who}. With --finish they get longer, and with --finish 0 nobody is waited \
         for, and what is under way may be done twice"
    )
}
