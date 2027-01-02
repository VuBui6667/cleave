//! `cleave split`: a machine divides. A part of those who are connected goes on
//! with a copy of it, on their open connections, and whoever comes later goes
//! to one or the other.
//!
//! The decision is one write into the valve. What comes after it
//! can be done by whoever finds it there, and again: so the one who stays with
//! the copy, and removes it when it is not needed any more, is the same who
//! comes after a crash.
//!
//! In the order in which it happens: `may` refuses, `cross` is all up to the
//! decision, `after` is what follows from it, for which `lead` says whom the edge
//! leads to the copy. `tend` stays with it, and comes after a crash, `state` is
//! what it sees, and `end` removes the copy.

mod after;
mod cross;
mod end;
mod lead;
mod may;
mod state;
mod tend;

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

pub use after::{are_known, replaced};
pub use state::{describe, is_lost, serves};
pub use tend::{look_after, settle};

use crate::clients::{Chosen, Server, Who};
use crate::cut::{self, Clock, Cut, Kept, step};
use crate::edge::{self, Caller};
use crate::replace::{self, Next};
use crate::valve::{self, Doors, Flow, Owner};
use crate::vx::{self, Machine};
use after::after;
use cross::cross;
use end::undo;
use state::{State, are_connected, state};

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(5);
/// How long after its end something may still be said on a connection,
/// while the copy is only waited for.
const LAST_WORDS_NOW: Duration = Duration::from_secs(3);
/// How much longer than it may take a machine may be with its answer, or the
/// kernel with letting everybody ask again.
const A_WHILE: Duration = Duration::from_secs(1);
/// How long it may take to say so.
const TO_SAY: Duration = Duration::from_secs(10);
/// How long whoever is himself a client of somebody has for his answers, in
/// seconds, if nothing is said about it.
const TO_FINISH: u64 = 3;

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    machine: String,
    /// The port on which it serves those who are to be divided, or more: 80,443
    #[arg(long, required = true, value_delimiter = ',')]
    port: Vec<u16>,
    #[command(flatten)]
    who: Who,
    /// The servers may write files, not only add to them: from then on each of
    /// the two machines has its own
    #[arg(long)]
    apart: bool,
    /// What the copy does before it is given anybody, in a shell: such as to end
    /// what must not run twice
    #[arg(long, value_name = "COMMAND")]
    first: Option<String>,
    /// What the original does once the others have left it, in a shell: such as
    /// to end what has gone with them, where the server does not do so by itself
    #[arg(long, value_name = "COMMAND")]
    then: Option<String>,
    /// The copy moves to this worker, live, as soon as it has its clients: for
    /// when the machine's own has no room. They come to it by way of the original
    #[arg(long, value_name = "WORKER")]
    to: Option<String>,
    /// The copy is made on that worker, and never needs room beside the original. It
    /// takes some ten seconds to make that ready, and whoever leaves is held for longer
    #[arg(long, requires = "to")]
    there: bool,
    /// How to run a command on Virtax's ingress node, such as "ssh ingress-0".
    /// Whoever comes from outside, by a public port, is led to the copy from there:
    /// without the original, and without its worker. Once for each ingress node
    #[arg(long, value_name = "COMMAND", requires = "to")]
    edge: Vec<String>,
    /// The same for other workers, if other machines are led as well.
    #[arg(skip)]
    worker: Vec<String>,
    /// Other ports, if the original is to be stopped: who is connected by these may be
    /// cut off.
    #[arg(skip)]
    without: Vec<u16>,
    /// The servers first answer whoever has asked them something, and nobody may ask
    /// anything new meanwhile: so nothing is done twice. If that takes more than this
    /// many seconds everything stays as it was. It is 3 for servers that are
    /// themselves connected to somebody, such as a database, and 0, which is not to
    /// wait, for all others
    #[arg(long, value_name = "SECONDS")]
    finish: Option<u64>,
    /// Give up, and leave everything as it was, when the connections have been
    /// held for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    patience: u64,
}

impl Order {
    /// Everybody leaves, for a while or for good, and comes directly.
    pub fn to_replace(order: &replace::Order) -> Result<Self> {
        Ok(Self {
            machine: order.machine.clone(),
            port: order.port.clone(),
            who: Who {
                take: "1/1".parse()?,
                peer: vec![],
                together: false,
            },
            apart: order.apart,
            first: None,
            then: None,
            to: Some(order.to.clone()),
            there: true,
            edge: order.edge.clone(),
            worker: order.worker.clone(),
            without: order.without.clone(),
            finish: order.finish,
            patience: order.patience,
        })
    }

    /// How long the servers have to answer everybody first, if they are to. What
    /// they have asked of somebody else would be done twice otherwise.
    fn finish(&self, servers: &[Server]) -> Option<Duration> {
        let asks = servers.iter().any(|one| !one.asks.is_empty());
        let limit = self.finish.unwrap_or(if asks { TO_FINISH } else { 0 });
        (limit > 0).then(|| Duration::from_secs(limit))
    }
}

#[derive(Args)]
pub struct Drain {
    /// The number of the split
    cut: u32,
    /// End the connections that are still there after this many seconds.
    /// Without it they last as long as they do
    #[arg(long, value_name = "SECONDS")]
    within: Option<u64>,
    /// Do not wait for it
    #[arg(long)]
    detach: bool,
}

/// Those who come from outside get to the copy without the original.
#[derive(Serialize, Deserialize)]
struct Direct {
    edges: Vec<edge::Node>,
    /// Where other machines are led to it that are connected to the original: this
    /// worker, and others.
    #[serde(default)]
    workers: Vec<edge::Node>,
    /// The public ports of the original, and those of the copy, once it has them.
    #[serde(default)]
    doors: Vec<edge::Door>,
    /// The copy's own address, once it has been given somebody.
    #[serde(default)]
    given: Option<Ipv4Addr>,
    /// This worker has started again since. Whom the copy has only the copy
    /// knows.
    #[serde(default)]
    alone: bool,
    /// The copy is to go, and the edge has been told that nobody new is for it.
    #[serde(default)]
    closed: bool,
}

/// What one who comes after has to know.
#[derive(Serialize, Deserialize)]
pub struct Away {
    #[serde(flatten)]
    doors: Doors,
    /// New connections go to both.
    shared: bool,
    /// Where this program is, inside the machine and its copy.
    place: String,
    /// The original's tap: once it starts again it has another one of that name.
    #[serde(default)]
    pub tap: String,
    /// Not only clients went along, but also what the machine had with others.
    #[serde(default)]
    pub keeps: bool,
    /// The other ports of the machine: nobody there leaves, and the original is not
    /// stopped while somebody is connected by one of them.
    #[serde(default)]
    pub beside: Vec<u16>,
    /// Those of these that the other end knows by another port than the machine.
    #[serde(default)]
    others: Vec<(Flow, u16)>,
    /// The copy, from before the decision on. There may have been others, whose
    /// fence was late.
    #[serde(default)]
    copy: Option<String>,
    /// What the original has yet to do.
    #[serde(default)]
    then: Option<String>,
    /// Where the copy has yet to go.
    #[serde(default)]
    to: Option<String>,
    /// The worker of the original, which is this one.
    #[serde(default)]
    pub from: Option<String>,
    /// What the copy may send to the outside, as the original may, if it has yet
    /// to be told so: until the decision it may send nothing.
    #[serde(default)]
    sends: Vec<String>,
    #[serde(default)]
    direct: Option<Direct>,
    /// The original is to start again, once nobody needs it.
    #[serde(default)]
    pub next: Option<Box<Next>>,
    /// The copy is to go when nobody needs it any more.
    #[serde(default)]
    pub drains: bool,
    /// When that is at the latest, in seconds since 1970.
    #[serde(default)]
    until: Option<u64>,
    /// The original has been replaced once more since. Nobody new comes to this copy any more,
    /// whatever becomes of the original: he is for the copy that was made after it.
    #[serde(default)]
    pub past: bool,
    /// The copy could not go to this worker yet: whoever is with it needs the original's still.
    #[serde(default)]
    pub stays: Option<String>,
    /// The copy was made on this other worker.
    #[serde(default)]
    there: Option<String>,
    /// What the copy writes may be lost: that was said.
    #[serde(default)]
    apart: bool,
    /// The copy is not removed, but only switched off.
    #[serde(default)]
    kept: Option<Kept>,
    /// Nothing leads to the copy any more, and it is being removed, or that is done. By now its
    /// address and its ports may be those of another copy, and nothing is to be said of them.
    #[serde(default)]
    pub cleared: bool,
}

impl Away {
    /// This worker has forgotten whom it has given to the copy.
    pub fn is_alone(&self) -> bool {
        self.direct.as_ref().is_some_and(|direct| direct.alone)
    }

    /// When it was begun, for those of one machine to be in order.
    pub fn begun(&self) -> u128 {
        let when = self.place.rsplit_once('-').map(|(_, when)| when.parse());
        when.and_then(Result::ok).unwrap_or_default()
    }

    /// What the valve has to know of it.
    fn is(&self) -> u32 {
        match self.direct {
            Some(_) => valve::HAS_AN_EDGE,
            None => 0,
        }
    }

    /// Has the program do something inside a machine, in time.
    fn ask(&self, machine: &str, patience: Duration, words: &[&str]) -> Result<Result<String>> {
        let words = [&["clients"], words].concat();
        vx::ask(machine, &self.place, patience, &words)
    }

    /// The same, with those who have come by the doors.
    fn ask_of(&self, machine: &str, patience: Duration, words: &[&str]) -> Result<Result<String>> {
        let address = self.doors.address.to_string();
        let ports: Vec<String> = self.doors.ports.iter().map(u16::to_string).collect();
        let doors = ["--address", &address, "--port", &ports.join(",")];
        self.ask(machine, patience, &[words, &doors].concat())
    }

    /// Whether whoever comes now may get to the original, as far as it is about
    /// what the original is.
    fn is_for_all(&self) -> bool {
        self.past || self.next.as_deref().is_none_or(Next::serves)
    }

    /// Whether nobody new is for the copy, whatever becomes of the original.
    fn has_enough(&self) -> bool {
        self.drains || self.past || self.next.as_deref().is_some_and(Next::serves)
    }

    /// Whom the original still has, and who has only begun there.
    pub fn still_at(&self, original: &str) -> Result<(Vec<Flow>, Vec<Flow>)> {
        let beside: Vec<String> = self.beside.iter().map(u16::to_string).collect();
        let beside = beside.join(",");
        let mut still = vec!["still", "--but", &self.place];
        if !beside.is_empty() {
            still.extend(["--beside", &beside]);
        }
        let all = match self.ask_of(original, TO_SAY, &still).flatten() {
            // It has started again from another disk, and knows nobody of before.
            Err(_) if vx::lacks(original, &self.place)? => return Ok((vec![], vec![])),
            all => all?,
        };
        let all: Option<Vec<(Flow, bool)>> = serde_json::from_str(&all)?;
        let (begun, stand): (Vec<_>, Vec<_>) =
            all.unwrap_or_default().into_iter().partition(|one| one.1);
        let flows = |all: Vec<(Flow, bool)>| all.into_iter().map(|(flow, _)| flow).collect();
        Ok((flows(stand), flows(begun)))
    }

    /// Whether this is a client's, and not what the machine had with others beside its
    /// clients.
    pub fn is_clients(&self, flow: &Flow) -> bool {
        self.doors.ports.contains(&flow.machine.port())
    }

    /// How whoever has this connection is known at the edge, if he comes from there: by
    /// each public port that leads to this one.
    fn callers(&self, flow: &Flow) -> impl Iterator<Item = Caller> {
        let doors = self.direct.iter().flat_map(|direct| &direct.doors);
        let doors = doors.filter(|door| door.port == flow.machine.port());
        doors.map(|door| Caller {
            address: flow.peer,
            door: door.known,
        })
    }

    /// The same for one that the machine has with another one of the cluster: there the
    /// original is known by its own address.
    fn inner(&self, flow: &Flow) -> Caller {
        let mut others = self.others.iter();
        let other = others.find_map(|(one, port)| (one == flow).then_some(*port));
        let port = other.unwrap_or(flow.machine.port());
        Caller {
            address: flow.peer,
            door: SocketAddrV4::new(self.doors.address, port),
        }
    }

    /// Whether other machines are led to the copy too, and not only who comes from outside.
    pub fn leads_machines(&self) -> bool {
        let direct = self.direct.as_ref();
        direct.is_some_and(|direct| !direct.workers.is_empty())
    }

    /// Whether he is among those whom the edge, or a worker, leads to the copy.
    pub fn is_led(&self, flow: &Flow, led: &[Caller]) -> bool {
        led.contains(&self.inner(flow)) || self.callers(flow).any(|one| led.contains(&one))
    }

    /// The machine's port to which the door leads by which he has come.
    fn behind(&self, caller: &Caller) -> Option<u16> {
        if *caller.door.ip() == self.doors.address {
            let mut others = self.others.iter();
            let other = others
                .find(|(flow, port)| flow.peer == caller.address && *port == caller.door.port());
            return Some(other.map_or(caller.door.port(), |(flow, _)| flow.machine.port()));
        }
        let doors = self.direct.iter().flat_map(|direct| &direct.doors);
        let mut doors = doors.filter(|one| one.known == caller.door);
        doors.next().map(|one| one.port)
    }

    /// Those who may come to the copy directly, and have not done so yet. They are
    /// asked something, and nobody waits for the answer here.
    pub fn are_late(&self) -> Result<Vec<Flow>> {
        let copy = self.copy.as_deref().context("there is no copy")?;
        let late = self.ask(copy, LONG, &["are-direct", &self.place, "--once"])??;
        Ok(serde_json::from_str(&late)?)
    }

    fn choose(&self, machine: &str, who: &Who) -> Result<Chosen> {
        let take = who.take.to_string();
        let peers: Vec<String> = who.peer.iter().map(ToString::to_string).collect();
        let mut words = vec!["choose", &self.place];
        if peers.is_empty() {
            words.extend(["--take", &take]);
        }
        words.extend(who.together.then_some("--together"));
        words.extend(peers.iter().flat_map(|peer| ["--peer", peer]));
        let answer = self.ask_of(machine, LONG, &words)??;
        serde_json::from_str(&answer).context("the machine answers something else")
    }
}

fn some(all: usize) -> String {
    match all {
        0 => "nobody".to_owned(),
        1 => "1 connection".to_owned(),
        all => format!("{all} connections"),
    }
}

/// What goes along with the clients.
fn with(beside: usize) -> String {
    match beside {
        0 => String::new(),
        beside => format!(", and {beside} beside them with machines of the cluster"),
    }
}

pub fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map(|now| now.as_secs()).unwrap_or_default()
}

pub fn split(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let number = divide(order, None, &clock)?;
    clock.say(match order.who.peer.is_empty() {
        true => "divided: whoever comes from now on goes to one of the two".to_owned(),
        false => "divided: whoever comes from now on goes to the original".to_owned(),
    });
    say!(
        "it stays so until `cleave drain {number}`, which removes the copy when nobody is connected to it"
    );
    Ok(())
}

/// Divides a machine, and gives the number of that. Somebody stays with it from
/// then on, and goes on with what is to become of the original.
pub fn divide(order: &Order, next: Option<Next>, clock: &Clock) -> Result<u32> {
    // SAFETY: geteuid has no conditions.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "this works on the worker's network, and has to run as root"
    );
    let machine = Machine::running(&order.machine)?;
    ensure!(
        valve::is_here(&valve::tap_name("virtax-x", &machine.id, &machine.net)),
        "the machine runs on {}, and this has to run there",
        machine.worker
    );
    // The valve would stand before what leads it there, and see that copy's address.
    let tap = valve::tap_name("virtax-x", &machine.id, &machine.net);
    ensure!(
        !edge::is_led(&tap, machine.address)?,
        "it is connected to a machine that has been replaced, and led to the copy of that: once \
         `cleave drain` has ended that one it can be divided"
    );
    if let Some(worker) = &order.to {
        vx::is_worker(worker)?;
        ensure!(
            *worker != machine.worker,
            "the machine runs on {worker}, and its copy does too without --to"
        );
    }
    if let Some(of) = cut::all().find(|cut| is_copy_of(cut, &machine.id)) {
        bail!(
            "{} is the copy of {} in cut {}, and who is connected to it has come by the original's \
             address: divide {} again, or `cleave drain {}`",
            machine.id,
            of.machine,
            of.number,
            of.machine,
            of.number
        );
    }
    cut::say_kept(Some(&machine.id))?;
    // By this they are in order, and the clock may have been put back since the last one.
    let since = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let last = cut::of(&machine.id).pop();
    let since = last.map_or(since, |last| since.max(last.work.split.begun() + 1));
    let ports: BTreeSet<u16> = order.port.iter().copied().collect();
    let mut away = Away {
        doors: Doors {
            address: machine.address,
            ports: ports.into_iter().collect(),
            together: order.who.together,
        },
        place: format!("/var/lib/cleave/split-{since}"),
        tap: valve::tap_name("virtax-x", &machine.id, &machine.net),
        keeps: false,
        beside: vec![],
        others: vec![],
        shared: order.who.peer.is_empty(),
        copy: None,
        then: order.then.clone(),
        to: order.to.clone(),
        from: Some(machine.worker.clone()),
        sends: machine.sends()?,
        direct: None,
        next: next.map(Box::new),
        drains: false,
        until: None,
        past: false,
        stays: None,
        there: None,
        apart: order.apart,
        kept: None,
        cleared: false,
    };
    if away.shared {
        valve::has_room(&away.doors)?;
    }
    if !order.edge.is_empty() {
        let known = vx::Port::of(&machine.id, &away.doors.ports)?;
        ensure!(
            !known.is_empty(),
            "no public port leads there: --edge is for those who come from outside by one"
        );
        let known: Vec<_> = known.iter().map(|port| port.at).collect();
        away.direct = Some(Direct {
            edges: edge::bring(&order.edge, &known)?,
            workers: match away.next {
                Some(_) => edge::workers(&order.worker)?,
                None => vec![],
            },
            doors: vec![],
            given: None,
            alone: false,
            closed: false,
        });
    }
    let (mut cut, _own) = Cut::begin(&machine.id, away)?;
    step("journal");
    let crossed = cross(order, clock, &mut cut, &machine);
    let away = &cut.work.split;
    if let Err(error) = crossed {
        return Err(match undo(&cut, away) {
            Ok(()) => {
                error.context("nothing has changed: everybody stays connected to the original")
            }
            Err(open) => error.context(cut.stays_open(&open)),
        });
    }
    let soon = crossed.ok().flatten();
    after(&cut, away, Some(clock), soon)
        .map_err(|open| anyhow!("the machine is divided; {}", cut.stays_open(&open)))?;
    step("ended");
    Ok(cut.number)
}

/// Whether a machine is the copy of this split.
fn is_copy_of(cut: &Cut, machine: &str) -> bool {
    cut.work.split.copy.as_deref() == Some(machine)
}

/// Writes into the journal that something is done which must not be done again.
pub fn is_done(cut: &Cut, change: impl FnOnce(&mut Away)) -> Result<()> {
    let done = Cut::change(cut.number, |cut| {
        change(&mut cut.work.split);
        Ok(())
    });
    done?.context("somebody else has ended it")
}

/// Whether a split stands: it is not something that is open.
pub fn stands(cut: &Cut) -> Result<bool> {
    Ok(valve::owner(cut.number)? == Some(Owner::Copy))
}

pub fn drain(order: &Drain) -> Result<()> {
    let clock = Clock::start();
    let number = order.cut;
    let mut name = String::new();
    let ends = Cut::change(number, |cut| {
        name.clone_from(&cut.name);
        let stands = stands(cut)?;
        let away = &mut cut.work.split;
        ensure!(
            stands,
            "cut {number} is not divided: `cleave settle {number}`"
        );
        away.drains = true;
        // Whoever has been told how long they have, is not told that they have for ever.
        if let Some(within) = order.within {
            away.until = Some(now() + within);
        }
        // Or once the original can do without what the copy has.
        match away.next.as_deref() {
            Some(next) if next.afresh => Ok(()),
            _ => valve::unshare(number),
        }
    });
    ends?.with_context(|| format!("there is no cut {number}"))?;
    // Only whoever holds the cut speaks with the edge. He removes the copy as well,
    // and what somebody else said there might come after that.
    let (begun, mut looked) = (Instant::now(), None::<Instant>);
    while let Some(cut) = Cut::read(number)?
        && let Some(direct) = &cut.work.split.direct
        && !direct.closed
    {
        ensure!(
            begun.elapsed() < LONG,
            "the edge does not know it yet, and is told again until it does: {}",
            cut::said(number)
        );
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            look_after(number)?;
            looked = Some(Instant::now());
        }
        thread::sleep(Duration::from_millis(50));
    }
    clock.say("whoever comes from now on goes to the original");
    if order.detach {
        return Ok(());
    }
    let mut before = None;
    while Cut::read(number)?.is_some() {
        look_after(number)?;
        let left = Cut::read(number)?.and_then(|cut| {
            let away = &cut.work.split;
            let state = match away.direct {
                Some(_) => state(&cut, away),
                None => State::Unknown,
            };
            // Of those who come directly only the copy knows, and it may not
            // answer just now.
            let is_known = away.direct.is_none() || matches!(state, State::Has(..) | State::Lost);
            let left = is_known.then(|| are_connected(&cut, away, LAST_WORDS_NOW, &state));
            left?.ok()
        });
        if let Some(left) = left.filter(|left| before != Some(*left))
            && matches!(valve::owner(number), Ok(Some(_)))
        {
            clock.say(format_args!("{} at the copy", some(left)));
            before = Some(left);
        }
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(1) && Cut::read(number)?.is_some() {
            thread::sleep(Duration::from_millis(50));
        }
    }
    match cut::kept(&name) {
        Some(kept) => clock.say(kept),
        None => clock.say("the copy is removed"),
    }
    Ok(())
}
