//! `cleave split`: a machine divides. A part of those who are connected goes on
//! with a copy of it, on their open connections, and whoever comes later goes
//! to one or the other.
//!
//! The decision is one write into the valve. What comes after it
//! can be done by whoever finds it there, and again: so the one who stays with
//! the copy, and removes it when it is not needed any more, is the same who
//! comes after a crash.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::mem;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::clients::{self, Chosen, Server, Talk, Who};
use crate::cut::{self, Clock, Cut, Kept, step};
use crate::edge::{self, Caller};
use crate::far;
use crate::held::{Fenced, Held};
use crate::pins;
use crate::reach;
use crate::replace::{self, Goes, Next, Seen};
use crate::sockets::Last;
use crate::valve::{self, Doors, Flow, Given, LAST_WORDS, Owner, Until, ways};
use crate::vx::{self, Machine};

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(5);
/// The live move reads all of the copy's memory, and so does the copy itself when
/// it wakes. Those whom it has been given would wait for both, so they are
/// served once before, if they want something. This is how long at most.
const TO_SERVE: Duration = Duration::from_secs(5);
/// Whoever wants nothing hears nothing. Once somebody has been served, and then nobody
/// more for so long, the others are such: until the copy has moved all of them need this
/// worker, and are lost with it.
const ALL_WHO_ASKED: Duration = Duration::from_millis(250);
/// Whoever had asked something while nobody was heard has asked it again by then, several times.
const TO_ASK_AGAIN: Duration = Duration::from_millis(500);
/// How long after its end something may still be said on a connection,
/// while the copy is only waited for.
const LAST_WORDS_NOW: Duration = Duration::from_secs(3);
/// How often a copy is asked whom it has.
const NOW_AND_THEN: Duration = Duration::from_secs(5);
/// How much longer than it may take a machine may be with its answer, or the
/// kernel with letting everybody ask again.
const A_WHILE: Duration = Duration::from_secs(1);
/// How often a machine is captured at most before anybody waits, and when that was short enough.
const CAPTURES: u32 = 5;
const IS_SHORT: Duration = Duration::from_secs(1);
/// How long a machine is listened to at most, before it is copied.
const LISTEN: Duration = Duration::from_hours(1);
/// How long nobody new is let in while a copy is told of the ways, at most, the first
/// time that it is tried. As a rule that takes a fifth of a second.
const TO_BE_TOLD: Duration = Duration::from_secs(3);
/// How long a copy on another worker may take to answer whoever asks whether it is reached, once
/// it is awake.
const TO_ANSWER: Duration = Duration::from_secs(1);
/// From so much memory on, in bytes, it is tried how long a copy takes to begin on the other worker.
const MUCH: u64 = 1 << 30;
/// If it takes longer than that it is made beside the original, and moves.
const IS_SOON: Duration = Duration::from_secs(2);
/// To make that ready takes ever longer the more there is, and that worker has to hold the memory
/// once more meanwhile. With more than this the copy is made beside the original at once, and moves.
const TOO_MUCH: u64 = 2 << 30;
/// How often it is tried to move a copy for which there was no room on the other worker.
const TO_MOVE: Duration = Duration::from_secs(30);
/// How long it may take to say so.
const TO_SAY: Duration = Duration::from_secs(10);
/// How long whoever is himself a client of somebody has for his answers, in
/// seconds, if nothing is said about it.
const TO_FINISH: u64 = 3;
/// How long after the time that they had, in seconds, those may still take whose
/// connections have been ended.
const TO_HEAR_IT: u64 = 10;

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

/// Up to the decision, and the decision. Gives those who wait for an order to lead whoever comes
/// from outside, if the copy can be reached by them at once.
fn cross(order: &Order, clock: &Clock, cut: &mut Cut, machine: &Machine) -> Result<Option<Soon>> {
    let away = &cut.work.split;
    let (id, name) = (&*cut.machine, &*cut.name);
    let tap = &away.tap.clone();
    let is_whole = away.next.is_some();
    vx::bring(id, &away.place)?;
    if is_whole {
        let ours = vx::addresses()?.into_iter();
        let ours = ours.filter(|one| *one != machine.address);
        let ours: Vec<String> = ours.map(|one| one.to_string()).collect();
        let file = format!("{}/{}", away.place, clients::OURS);
        vx::write(id, &file, &ours.join("\n"))?;
    }
    let chosen = away.choose(id, &order.who)?;
    may_divide(order, clock, &chosen, is_whole)?;
    let promised = order.finish(&chosen.servers);
    if is_whole {
        may_stop(order, &chosen)?;
        may_go_along(away, &chosen, cut.number)?;
    }
    ensure!(
        away.direct.is_none() || chosen.anywhere,
        "the server listens on one address of the machine's only, and whoever is led to the copy \
         from outside comes by another: --edge is not for it"
    );
    if order.to.is_some() {
        away.ask(id, LONG, &["can-go-far"])
            .flatten()
            .context("no way leads to the copy on another worker")?;
    }
    pins::sweep();
    valve::guard_original(tap, Some(cut.number))?;
    let since = Instant::now();
    let patience = Duration::from_secs(order.patience);
    let listens = match order.finish.unwrap_or(TO_FINISH) {
        0 => 0,
        most => valve::listen(
            away.doors.address,
            LISTEN + Duration::from_secs(most) + patience,
        )?,
    };
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connections with it.
    let keep = ["clients", "keep", &machine.address.to_string(), &away.place];
    vx::ask(id, &away.place, LONG, &keep)
        .flatten()
        .context("giving the machine its address a second time")?;
    let mut point = capture_until_short(id, name)?;
    // To make it ready there takes a while. If only some leave few of them may be left then.
    let mut to = order.to.as_deref().filter(|_| order.there);
    if to.is_some() && machine.memory > TOO_MUCH {
        clock.say(format_args!(
            "it has more than {} GiB of memory: its copy is made here, and moves",
            TOO_MUCH >> 30
        ));
        to = None;
    }
    let wanted = to;
    to = to.filter(|worker| vx::keep_on(&point, worker, LONG).is_ok());
    if to.is_some() {
        // Meanwhile much may have been written.
        point = capture_until_short(id, name)?;
    }
    if machine.memory > MUCH
        && let Some(worker) = to
    {
        to = to.filter(|_| begins_soon(clock, machine, name, &point, worker));
        capture_until_short(id, name)?;
    }
    if wanted.is_some() && to.is_none() {
        let _ = vx::keep_nowhere(name); // or it is given up with all else
    }
    let mut there = to.map(There::on);
    clock.say("ready to hold");
    step("ready");

    // Others may have come meanwhile, and some have gone. A server that asked nobody
    // before may do so now, and one that did may again in a moment.
    let looks = Instant::now();
    let mut chosen = away.choose(id, &order.who)?;
    if looks.elapsed() > A_WHILE {
        // It had many files to look at, and its memory has gone on changing. That is done once.
        capture_until_short(id, name)?;
        chosen = away.choose(id, &order.who)?;
    }
    let mut quiet = None;
    while let Some(limit) = promised
        .or_else(|| order.finish(&chosen.servers))
        .filter(|_| quiet.is_none())
    {
        let shut = finish(clock, cut, (since, listens), limit, patience)?;
        quiet = Some((listens, shut));
        chosen = away.choose(id, &order.who)?;
    }
    if quiet.is_none() {
        valve::ask_now(&away.doors, 0, 0)?; // nobody has to listen any more
    }
    let flows: &[Flow] = &chosen.leave;
    ensure!(
        is_whole || !flows.is_empty(),
        "nobody of them is connected any more"
    );
    may_have_its_own(order, &chosen)?;
    let mut unled = Unled::default();
    if is_whole {
        // Making ready has taken a while, and the server may have connected to others.
        may_stop(order, &chosen)?;
        unled = may_go_along(away, &chosen, cut.number)?;
        let mut beside = chosen.beside.clone();
        beside.retain(|port| !order.without.contains(port));
        cut.work.split.beside = beside;
    }
    let away = &cut.work.split;
    if !chosen.homes.is_empty() {
        valve::expect(cut.number, &away.doors, &chosen.homes)?;
    }
    if is_whole {
        valve::expect_all(cut.number, &away.doors)?;
        let beside = Doors {
            address: machine.address,
            ports: chosen.beside.clone(),
            together: false,
        };
        valve::leaves(tap, cut.number, &beside)?;
        cut.work.split.keeps |= chosen.servers.iter().any(|one| !one.keeps.is_empty());
        cut.write()?;
    }
    let away = &cut.work.split;
    let hops = chosen.hops.clone();
    let held = Held::begin(
        cut.number,
        tap,
        machine.address,
        flows,
        hops,
        away.is(),
        patience,
    )?;
    step("silent");
    let (mut many, mut beside) = (flows.len(), 0);
    if is_whole || !chosen.homes.is_empty() {
        // From now on nobody comes from their addresses, but one may have.
        let mut again = vec!["again", &*away.place];
        again.extend(is_whole.then_some("--all"));
        let all = away.ask_of(id, held.left(), &again)??;
        let all: Vec<Flow> = serde_json::from_str(&all)?;
        let more: Vec<Flow> = all.into_iter().filter(|one| !flows.contains(one)).collect();
        unled.may_go_along(&more)?;
        let others = valve::hold_more(cut.number, &more, &held.hops)?;
        beside = more.iter().filter(|one| !away.is_clients(one)).count();
        many += more.len() - beside;
        if beside > 0 && !away.keeps || !others.is_empty() {
            cut.work.split.keeps |= beside > 0;
            cut.work.split.others = others;
            cut.write()?;
        }
    }
    clock.say(match is_whole {
        true => format!("held: nobody speaks on {}{}", some(many), with(beside)),
        false => format!(
            "held: nobody speaks on {}, the other {} go on",
            some(many),
            chosen.all - flows.len()
        ),
    });
    step("held");
    if let Some(there) = &mut there {
        there.begin(cut);
    }
    let done = hand_over(order, clock, cut, machine, &held, quiet, &unled, &mut there);
    let (copy, (came, beside)) = done.map_err(|error| {
        if held.left().is_zero() {
            anyhow!("the copy was not ready within {} s", order.patience)
        } else {
            error
        }
    })?;
    clock.say(format_args!(
        "given to the copy {copy}: {}{}, held for {} ms",
        some(came),
        with(beside),
        held.since.elapsed().as_millis()
    ));
    step("given");
    Ok(there.and_then(|there| there.soon))
}

/// Another worker, on which the copy is to be made.
struct There {
    worker: String,
    begun: Option<JoinHandle<Result<Soon>>>,
    soon: Option<Soon>,
}

/// What it takes to lead whoever comes to the copy without the original, but for the order: from
/// the decision until that is done everybody would be lost with the original's worker.
struct Soon {
    machines: Vec<vx::One>,
    edges: edge::Ready,
    workers: edge::Ready,
    /// The copy knows that these may come directly.
    told: HashSet<Flow>,
}

impl There {
    fn on(worker: &str) -> Self {
        Self {
            worker: worker.to_owned(),
            begun: None,
            soon: None,
        }
    }

    /// Once nobody speaks: whoever begins after that is not among those who are led.
    fn begin(&mut self, cut: &Cut) {
        if cut.work.split.direct.is_some() {
            let number = cut.number;
            self.begun = Some(thread::spawn(move || Soon::of(number)));
        }
    }

    /// Those of whom the copy is told that they may come directly.
    fn told(&mut self, cut: &Cut) -> Result<HashSet<Flow>> {
        let Some(begun) = self.begun.take() else {
            return Ok(HashSet::new());
        };
        // Then it is done after the decision, as if nothing had been begun.
        let Ok(mut soon) = begun.join().expect("no panic") else {
            return Ok(HashSet::new());
        };
        let direct = cut.work.split.direct.as_ref();
        let leads_machines = direct.is_some_and(|direct| !direct.workers.is_empty());
        let mut all = valve::standing(cut.number)?;
        let is_ours = |flow: &Flow| {
            soon.machines
                .iter()
                .any(|one| one.address == *flow.peer.ip())
        };
        all.retain(|flow| leads_machines || !is_ours(flow));
        soon.told = all.into_iter().collect();
        Ok(self.soon.insert(soon).told.clone())
    }
}

impl Soon {
    fn of(number: u32) -> Result<Self> {
        let cut = Cut::read(number)?.context("somebody else has ended it")?;
        let away = &cut.work.split;
        let direct = away.direct.as_ref().context("it has no edge")?;
        let machines = vx::machines()?;
        let mut flows = valve::standing(number)?;
        flows.sort_unstable_by_key(|flow| *flow.peer.ip());
        flows.dedup_by_key(|flow| *flow.peer.ip());
        let theirs = edge::Order {
            with: flows.iter().map(|flow| away.inner(flow)).collect(),
            taps: Some(taps(&machines)),
            ..edge::Order::default()
        };
        Ok(Self {
            edges: edge::ready(&direct.edges, &edge::Order::default())?,
            workers: edge::ready(&direct.workers, &theirs)?,
            machines,
            told: HashSet::new(),
        })
    }
}

/// Captures the machine while everything runs, so that the capture for which everybody waits has
/// little to save: only what is written after the last one. The first one saves all of the
/// memory, and what is written meanwhile is much if that takes long. So it is done again until
/// it gets no shorter. Gives the last one.
fn capture_until_short(id: &str, name: &str) -> Result<String> {
    let mut before = None::<Duration>;
    let mut point = String::new();
    for _ in 0..CAPTURES {
        let since = Instant::now();
        point = vx::make(&["machine", "capture", id, "--name", name])?;
        vx::run(&["point", "wait", &point])?;
        let took = since.elapsed();
        if took < IS_SHORT || before.is_some_and(|before| took > before * 3 / 4) {
            break;
        }
        before = Some(took);
    }
    Ok(point)
}

/// Whether a copy begins as soon on another worker, to which most of the point has been brought,
/// as it would beside the original. That worker has to read what is in the copy's memory, and if
/// that is much it takes long. So one is made there before anybody has to wait. It says nothing
/// to anybody, as the one that is to come, and is removed again.
fn begins_soon(clock: &Clock, machine: &Machine, name: &str, point: &str, worker: &str) -> bool {
    let since = Instant::now();
    let copy = machine.copy(worker, point, name, vx::knows_silent());
    let took = copy.and_then(|copy| {
        let answers = vx::until(IS_SOON * 5, SHORT, || vx::inside(&copy.id, "true"));
        let took = since.elapsed();
        vx::away_with(&copy.id, LONG)?;
        answers.map(|_| took)
    });
    match took {
        Ok(took) => {
            let is_soon = took < IS_SOON;
            let then = if is_soon {
                ""
            } else {
                ": it is made here, and moves"
            };
            clock.say(format_args!(
                "a copy on {worker} answers after {:.1} s, as one has shown that is gone again{then}",
                took.as_secs_f32()
            ));
            is_soon
        }
        Err(error) => {
            note!("no copy on {worker} now, so it is made here, and moves: {error:#}");
            false
        }
    }
}

/// Refuses if another machine that goes along is itself about to be somewhere else, or is
/// where nobody leads it to the copy: it would get there by the original's tap, and
/// Virtax may start that one on another worker.
fn may_go_along(away: &Away, chosen: &Chosen, own: u32) -> Result<Unled> {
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

/// Refuses if somebody is connected by a port that nobody has named: he does not leave,
/// and would be cut off when the original is stopped.
fn may_stop(order: &Order, chosen: &Chosen) -> Result<()> {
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

/// The machines on workers that nobody has named, by address: each one's worker, and its
/// name.
#[derive(Default)]
struct Unled(BTreeMap<Ipv4Addr, (String, String)>);

impl Unled {
    fn of(away: &Away) -> Result<Self> {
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

    fn may_be(&self, peers: &HashSet<Ipv4Addr>) -> Result<()> {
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
    fn may_go_along(&self, flows: &[Flow]) -> Result<()> {
        self.may_be(&flows.iter().map(|flow| *flow.peer.ip()).collect())
    }
}

/// Has the servers answer whoever has asked them something, while nobody may ask
/// anything new. So nothing is in the middle of its work when the machine is
/// copied, and nothing is done by both of the two. The machine has been listened
/// to since then, and is until then. Says until when nobody may ask.
fn finish(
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

/// Says what follows from it that there are two of the servers, or refuses.
fn may_divide(order: &Order, clock: &Clock, chosen: &Chosen, is_whole: bool) -> Result<()> {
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
fn may_have_its_own(order: &Order, chosen: &Chosen) -> Result<()> {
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

/// What is done while the connections are held: gives the copy's id, and how
/// many have come with it.
#[expect(clippy::too_many_arguments)]
fn hand_over(
    order: &Order,
    clock: &Clock,
    cut: &mut Cut,
    machine: &Machine,
    held: &Held,
    quiet: Option<(Until, Until)>,
    unled: &Unled,
    there: &mut Option<There>,
) -> Result<(String, (usize, usize))> {
    let away = &cut.work.split;
    let name = &*cut.name;
    let point = vx::make(&["machine", "capture", &cut.machine, "--name", name])?;
    vx::run(&["point", "wait", &point])?;
    step("captured");
    if let Some((listens, shut)) = quiet {
        ensure!(
            valve::ask_now(&away.doors, listens, shut)?,
            "somebody may have asked something unheard before the machine was copied: another \
             command has been at it, or that took too long"
        );
    }
    let mut is_there = there.as_mut();
    let (fenced, (came, beside, late)) = loop {
        let Some(there) = &is_there else {
            let fenced = held.copy(clock, machine, &point, name)?;
            let came = wakes(away, held.left(), &fenced.copy, &[])?;
            break (fenced, came);
        };
        let worker = &there.worker;
        match wakes_there(away, held, machine, worker, &point, name) {
            Ok(done) => break done,
            // Everybody waits. If there is time for another one it is made here, and moves later.
            Err(error) => {
                note!("no copy on {worker}, so it is made beside the original: {error:#}");
                is_there = None;
            }
        }
    };
    let copy = &fenced.copy;
    // So whoever is to come to it directly need not wait for that.
    let doors = away.direct.as_ref().map(|_| {
        let (machine, ports) = (cut.machine.clone(), away.doors.ports.clone());
        let (name, copy) = (cut.name.clone(), copy.id.clone());
        thread::spawn(move || doors(&machine, &ports, &name, &copy))
    });
    ensure!(
        came > 0 || away.next.is_some(),
        "nobody of them is connected any more"
    );
    if !late.is_empty() {
        // The server has begun these while the machine was copied. From the copy they are
        // heard, once it is given what it has.
        unled.may_go_along(&late)?;
        let others = valve::hold_more(cut.number, &late, &held.hops)?;
        cut.work.split.keeps = true;
        cut.work.split.others.extend(others);
        clock.say(format_args!(
            "the server has begun {} since then, which nobody has heard of: that goes along as well",
            some(late.len())
        ));
    }
    if let Some(there) = &mut is_there {
        // From the first moment on it is reached by the way that leads everywhere.
        let ways = valve::leads_there(cut.number, copy.address)?;
        let direct = there.told(cut)?;
        teach(
            &cut.work.split,
            &copy.id,
            copy.address,
            &ways,
            &direct,
            true,
        )?;
        step("taught");
    }
    if let Some(first) = &order.first {
        vx::inside(&copy.id, first).context("what the copy does first")?;
    }
    // If it has none yet it gets them later.
    if let (Some(doors), Some(direct)) = (doors, &mut cut.work.split.direct) {
        direct.doors = doors.join().expect("no panic").unwrap_or_default();
    }
    cut.work.split.copy = Some(copy.id.clone());
    if let Some(there) = is_there {
        cut.work.split.there = Some(there.worker.clone());
        cut.work.split.to = None;
    }
    cut.write()?;
    step("checked");
    Ok((held.give(fenced)?, (came, beside)))
}

/// How many clients a copy has, how many connections beside them, and which of these nobody knows
/// but the copy.
type Came = (usize, usize, Vec<Flow>);

/// Whom the copy has once it is awake.
fn wakes(away: &Away, within: Duration, copy: &Machine, more: &[&str]) -> Result<Came> {
    let (address, own) = (away.doors.address.to_string(), copy.address.to_string());
    let (until, seconds) = (Instant::now() + within, within.as_secs() + 1);
    let left = || until.saturating_duration_since(Instant::now());
    let seconds = seconds.to_string();
    let take = ["take", &away.place, "--address", &address, "--own", &own];
    let take = [&take[..], &["--patience", &seconds], more].concat();
    let came = vx::until(within, SHORT, || away.ask(&copy.id, left(), &take))
        .context("the copy does not answer")??;
    Ok(serde_json::from_str(&came)?)
}

/// The same with a copy that is made on another worker, and reached from here.
fn wakes_there(
    away: &Away,
    held: &Held,
    machine: &Machine,
    worker: &str,
    point: &str,
    name: &str,
) -> Result<(Fenced, Came)> {
    let fenced = held.copy_there(machine, worker, point, name)?;
    let copy = &fenced.copy;
    let until = Instant::now() + held.left_for_this();
    let is_awake = AtomicBool::new(false);
    let done = thread::scope(|scope| -> Result<_> {
        let reached = scope.spawn(|| {
            reach::is_reached(&away.tap, machine.address, copy.address, || {
                Instant::now() < until && !is_awake.load(Ordering::Relaxed)
            })
        });
        let came = wakes(away, held.left_for_this(), copy, &["--hushed"]);
        // Once it is awake it has a little time to answer.
        if came.is_ok() && !reached.is_finished() {
            let since = Instant::now();
            while !reached.is_finished() && since.elapsed() < TO_ANSWER {
                thread::sleep(SHORT);
            }
        }
        is_awake.store(true, Ordering::Relaxed);
        let reached = reached.join().expect("no panic");
        let came = came?;
        reached.context("it is not reached from here")?;
        Ok(came)
    });
    if done.is_err() {
        // Its name is the cut's, so it is removed with all else.
        let _ = vx::run(&["machine", "stop", &copy.id]);
    }
    Ok((fenced, done?))
}

/// Writes into the journal that something is done which must not be done again.
pub fn is_done(cut: &Cut, change: impl FnOnce(&mut Away)) -> Result<()> {
    let done = Cut::change(cut.number, |cut| {
        change(&mut cut.work.split);
        Ok(())
    });
    done?.context("somebody else has ended it")
}

/// From now on the copy is reached as one machine reaches another. Everybody
/// speaks meanwhile.
fn go_far(cut: &Cut, away: &Away, copy: &str) -> Result<()> {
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
fn teach(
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
struct Edge {
    shared: bool,
    /// The original is not there.
    alone: bool,
}

impl Edge {
    fn of(away: &Away, has_original: bool, has_copy: bool) -> Self {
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
fn say(away: &Away, is: Edge) -> Result<Vec<Caller>> {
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
fn taps(machines: &[vx::One]) -> Vec<edge::Tap> {
    let taps = machines.iter().map(|one| edge::Tap {
        name: valve::tap_name("virtax-x", &one.id, &one.net),
        address: one.address,
    });
    taps.collect()
}

fn inner(away: &Away, is: Edge, machines: &[vx::One], flows: &[&Flow]) -> Result<edge::Order> {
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
fn lead(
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
fn are_direct(away: &Away, copy: &str, led: &[Caller]) -> Result<String> {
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
fn doors(machine: &str, ports: &[u16], name: &str, copy: &str) -> Result<Vec<edge::Door>> {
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

/// Those of the same machine that were begun before this one, and are still there: each has
/// a copy with the clients of an older version.
fn older(cut: &Cut) -> Vec<Cut> {
    let mut all = cut::of(&cut.machine);
    all.retain(|one| one.work.split.begun() < cut.work.split.begun());
    all
}

/// The one that was begun last, if that is another one.
fn newest(cut: &Cut) -> Option<Cut> {
    let last = cut::of(&cut.machine).pop()?;
    (last.work.split.begun() > cut.work.split.begun()).then_some(last)
}

/// Whether the machine does not run just now, because of one that was begun later. What is in
/// it can only be taken away while it runs.
fn starts_again(cut: &Cut) -> bool {
    let last = newest(cut).and_then(|last| last.work.split.next);
    last.is_some_and(|next| next.is_between())
}

/// The cuts of the same machine with which it has started again, or will.
pub fn replaced(cut: &Cut) -> Vec<u32> {
    let mut all = cut::of(&cut.machine);
    all.retain(|one| one.work.split.next.is_some());
    all.iter().map(|one| one.number).collect()
}

/// Before the original starts again the valve has to know what each of the copies has, or it
/// may take a port that one of them still has with another machine. After this worker has
/// started again whoever stays with one of the older ones has to say so first.
pub fn are_known(cut: &Cut) -> Result<()> {
    for one in older(cut) {
        let (number, away) = (one.number, &one.work.split);
        if away.cleared {
            continue; // it waits until the machine runs
        }
        ensure!(
            stands(&one)?,
            "cut {number} of the same machine is not taken up again yet"
        );
        if away.is_alone() {
            let State::Has(all, _) = state(&one, away) else {
                ensure!(
                    is_lost(&one, away),
                    "the copy of cut {number} does not say what it has"
                );
                continue;
            };
            know(&one, away, &all)?;
        }
    }
    Ok(())
}

/// Tells the valve what the copy has with other machines, once this worker has forgotten it.
fn know(cut: &Cut, away: &Away, has: &HashSet<Flow>) -> Result<()> {
    let begun = |flow: &&Flow| !away.is_clients(flow) && *flow.machine.ip() == away.doors.address;
    let begun: Vec<Flow> = has.iter().filter(begun).copied().collect();
    valve::know(cut.number, &begun, &away.others)
}

/// After the decision. May be done twice.
fn after(cut: &Cut, away: &Away, clock: Option<&Clock>, soon: Option<Soon>) -> Result<()> {
    let given = Given::of(cut.number)?;
    given.is_its_own()?;
    if away.next.is_some() {
        // Long before the original stops, or they would take whoever comes then.
        for one in older(cut).iter().filter(|one| !one.work.split.past) {
            let done = Cut::change(one.number, |cut| {
                cut.work.split.past = true;
                Ok(())
            });
            done?; // or it has come to its end meanwhile
        }
        step("past");
    }
    if away.direct.as_ref().is_some_and(|one| one.given.is_none()) {
        is_done(cut, |away| {
            if let Some(direct) = &mut away.direct {
                direct.given = Some(given.address);
            }
        })?;
    }
    // If this worker has started again before the copy had left it, the copy has as well, and
    // nothing can be done for those who were there: whoever stays with the cut says so.
    let is_over = away.is_alone() && is_lost(cut, away);
    let copy = away.copy.as_deref().filter(|_| !is_over);
    let to = away.to.as_deref().zip(copy).filter(|_| !away.drains);
    if let (Some(worker), Some(copy)) = (&away.there, copy) {
        // Everybody is its own now, and nobody else speaks for them.
        thread::scope(|scope| {
            let sends = scope.spawn(|| may_send(cut, away, copy));
            let own = given.address.to_string();
            if let Err(error) = away.ask(copy, LONG, &["speak", "--own", &own]).flatten()
                && vx::runs(copy)?
            {
                return Err(error.context("letting the copy speak"));
            }
            sends.join().expect("no panic")
        })?;
        if let Some(clock) = clock {
            clock.say(format_args!("the copy runs on {worker}"));
        }
        step("speaks");
    }
    // Without a clock somebody has come after, and looks first who of the two is there.
    let leads = clock.filter(|_| away.direct.is_some() && !away.drains);
    let guide = |copy: &str, soon: Option<Soon>| {
        let order = |soon| {
            let is = Edge::of(away, away.is_for_all(), true);
            lead(cut, copy, is, &HashSet::new(), vec![], pins::now(), soon)
        };
        let led = soon.map_or_else(
            || order(None),
            |soon| {
                let led = order(Some(soon));
                if let (Ok(led), Some(clock)) = (&led, clock) {
                    clock.say(format_args!("led there directly: {}", some(led.len())));
                }
                led.or_else(|error| {
                    note!("leading those from outside to the copy, for the first time: {error:#}");
                    order(None)
                })
            },
        );
        step("led");
        led
    };
    // Until the copy has left this worker, and those from outside come to it directly, all of
    // them are lost with it. So that comes first, and what is still to be done in the two
    // machines goes on beside it.
    let led = thread::scope(|scope| -> Result<_> {
        let ends = scope.spawn(|| part(cut, away, copy));
        let mut led = None;
        match copy.filter(|_| away.there.is_some()) {
            Some(copy) => led = leads.map(|_| guide(copy, soon)),
            None => drop(thread::spawn(|| drop(soon))),
        }
        if let Some((_, copy)) = to
            && !ways::are_taken(cut.number)?
        {
            go_far(cut, away, copy).context("leading a way to the copy that goes everywhere")?;
        }
        ends.join().expect("no panic")?;
        Ok(led)
    })?;
    if let Some(copy) = copy {
        may_send(cut, away, copy)?;
    }
    if to.is_some() {
        are_served(cut, away)?;
    }
    let led = thread::scope(|scope| -> Result<_> {
        let later = leads.zip(copy).filter(|_| led.is_none());
        let later = later.map(|(_, copy)| scope.spawn(move || guide(copy, None)));
        if let Some((worker, copy)) = to {
            go(cut, copy, worker, clock)?;
        }
        Ok(led.or_else(|| later.map(|led| led.join().expect("no panic"))))
    })?;
    if let (Some(clock), Some(led), Some(copy)) = (clock, led, copy) {
        match led.and_then(|led| are_direct(away, copy, &led)) {
            Ok(said) => clock.say(said),
            // They get there all the same, and this is tried again.
            Err(error) => note!("leading those from outside to the copy: {error:#}"),
        }
        step("direct");
    }
    if let Some(then) = &away.then {
        // Who is divided stays so, whatever comes of it.
        if let Err(error) = vx::inside(&cut.machine, then) {
            note!("what the original was to do then: {error:#}");
        }
        is_done(cut, |away| away.then = None)?;
    }
    Ok(())
}

/// The copy is a machine as the original is, and may speak to the same.
fn may_send(cut: &Cut, away: &Away, copy: &str) -> Result<()> {
    if Cut::read(cut.number)?.is_none_or(|cut| cut.work.split.sends.is_empty()) {
        return Ok(());
    }
    match vx::let_out(copy, &away.sends) {
        Err(error) if vx::runs(copy)? => {
            Err(error.context("letting the copy speak to the outside"))
        }
        _ => is_done(cut, |away| away.sends = vec![]),
    }
}

/// Ends in each of the two who is with the other one, and has new ones divided.
fn part(cut: &Cut, away: &Away, copy: Option<&str>) -> Result<()> {
    // At the original those who have left are gone, as they are for whoever
    // serves them there. One that has started again from another disk knows
    // nothing of them, nor of this program.
    let leave = ["leave", &away.place];
    match away.ask_of(&cut.machine, LONG, &leave).flatten() {
        Ok(stay) if away.doors.together => {
            valve::stay(&away.doors, &serde_json::from_str::<Vec<_>>(&stay)?)?;
        }
        Err(error) if vx::runs(&cut.machine)? && !vx::lacks(&cut.machine, &away.place)? => {
            return Err(error.context("ending at the original who has left"));
        }
        _ => {}
    }
    if away.shared && !away.has_enough() && !away.is_alone() {
        share(cut, away)?;
    }
    let rest = ["rest", &away.place];
    if let Some(copy) = copy
        && let Err(error) = away.ask(copy, LONG, &rest).flatten()
        && vx::runs(copy)?
    {
        return Err(error.context("ending in the copy who has not come"));
    }
    // Somebody may have left whom the original's server had not accepted yet.
    if let Err(error) = away.ask(&cut.machine, LONG, &rest).flatten()
        && vx::runs(&cut.machine)?
        && !vx::lacks(&cut.machine, &away.place)?
    {
        return Err(error.context("ending at the original who has left, and was at its door"));
    }
    Ok(())
}

/// Moves the copy to its worker.
fn go(cut: &Cut, copy: &str, worker: &str, clock: Option<&Clock>) -> Result<()> {
    match (vx::go(copy, worker), clock) {
        (Ok(()), Some(clock)) => clock.say(format_args!("the copy runs on {worker}")),
        (Ok(()), None) => {}
        // It is reached all the same, and can go later.
        (Err(error), _) => {
            note!(
                "the copy stays where it is, and whoever is with it needs this worker still. That \
                 it moves to {worker} is tried again every {} s: {error:#}",
                TO_MOVE.as_secs()
            );
            is_done(cut, |away| away.stays = Some(worker.to_owned()))?;
        }
    }
    step("moved");
    pins::sweep();
    is_done(cut, |away| away.to = None)
}

/// Waits until the copy has answered whoever wants something of it, but not for long.
fn are_served(cut: &Cut, away: &Away) -> Result<()> {
    let since = Instant::now();
    let served = || valve::are_served(cut.number, |flow| away.is_clients(flow));
    let (mut last, mut before) = (None::<Instant>, served()?);
    while !before.is_all() && since.elapsed() < TO_SERVE {
        thread::sleep(Duration::from_millis(20));
        let now = served()?;
        if now.some > before.some || last.is_none() && now.some > 0 {
            last = Some(Instant::now());
        }
        if last.is_some_and(|at| at.elapsed() > ALL_WHO_ASKED) {
            break;
        }
        if since.elapsed() > TO_ASK_AGAIN && !valve::has_heard(cut.number)? {
            break;
        }
        before = now;
    }
    Ok(())
}

/// Whoever comes by the original's tap goes to the copy as well, or only there.
fn share(cut: &Cut, away: &Away) -> Result<()> {
    if away.next.is_some() {
        valve::expect_all(cut.number, &away.doors)?;
    }
    valve::share(cut.number, &away.doors)
}

/// Before the decision: nothing has been.
fn undo(cut: &Cut, away: &Away) -> Result<()> {
    if valve::owner(cut.number)? == Some(Owner::Nobody) {
        valve::home(cut.number)?;
    }
    valve::ask_now(&away.doors, 0, 0)?;
    valve::stay_after_all(cut.number)?;
    clean(cut, away)
}

/// Nobody needs the copy any more.
fn end(cut: &Cut, away: &Away) -> Result<()> {
    clear(cut, away)?;
    let kept = kept(cut, away)?;
    is_done(cut, |away| (away.cleared, away.kept) = (true, kept))?;
    let cut = Cut::read(cut.number)?.context("somebody else has ended it")?;
    clean(&cut, &cut.work.split)
}

/// The copy, if it has written something that the original does not have. One that somebody has
/// switched off cannot be asked.
fn kept(cut: &Cut, away: &Away) -> Result<Option<Kept>> {
    let Some(copy) = away.copy.as_deref().filter(|_| !away.apart) else {
        return Ok(None);
    };
    let begun = Instant::now();
    loop {
        let wrote = match away.ask(copy, clients::TO_LOOK_LONG, &["wrote", &away.place]) {
            Ok(Ok(all)) => Ok(serde_json::from_str(&all)?),
            Ok(Err(why)) => Err(why),
            Err(_) if !vx::runs(copy)? => return Ok(None),
            Err(why) if begun.elapsed() > LONG => Err(why),
            Err(_) => {
                thread::sleep(A_WHILE);
                continue;
            }
        };
        return Ok(Kept::of(&cut.machine, copy, wrote));
    }
}

fn clean(cut: &Cut, away: &Away) -> Result<()> {
    if !away.cleared {
        clear(cut, away)?;
        is_done(cut, |away| away.cleared = true)?;
    }
    cut.clean(away.kept.as_ref())?;
    if valve::owner(cut.number)?.is_some() {
        valve::forget(cut.number)?;
    }
    pins::sweep();
    step("gone");
    // That takes some seconds, and meanwhile it may have been stopped for a later copy. By the
    // time that it is known not to run it may do so again.
    let runs = vx::until(LONG, A_WHILE, || {
        let was_between = starts_again(cut);
        let runs = vx::runs(&cut.machine)?;
        ensure!(
            runs || !was_between && !starts_again(cut),
            "{} is just starting again",
            cut.machine
        );
        Ok(runs)
    })?;
    cut.leave(&away.place, away.doors.address, runs)?;
    cut.end(away.kept.as_ref())
}

/// Nobody is led to the copy any more.
fn clear(cut: &Cut, away: &Away) -> Result<()> {
    valve::unshare(cut.number)?;
    valve::speaks_again(cut.number)?;
    if let Some(copy) = &away.copy {
        // Whoever is at the other end would keep them for hours, and take the next copy that gets
        // this address for this one. If the copy is gone they are told by the original, which has
        // none of them.
        let own = Given::of(cut.number).ok().map(|given| given.address);
        let own = own.filter(|own| !own.is_unspecified());
        let own = own.map(|own| own.to_string());
        let part = [&["part", &away.place][..], &words(&own)].concat();
        let _ = away.ask(copy, A_WHILE * 5, &part);
    }
    if let Some(direct) = &away.direct {
        let order = edge::Order {
            doors: direct.doors.clone(),
            ..edge::Order::default()
        };
        if !order.doors.is_empty() {
            edge::leave(&direct.edges, &order)?;
        }
        if direct.given.is_some() {
            let order = edge::Order {
                copy: direct.given,
                taps: Some(vec![]),
                ..edge::Order::default()
            };
            edge::leave(&direct.workers, &order)?;
        }
    }
    Ok(())
}

/// Whether a split stands: it is not something that is open.
pub fn stands(cut: &Cut) -> Result<bool> {
    Ok(valve::owner(cut.number)? == Some(Owner::Copy))
}

/// The copy's own address, if somebody may come by that.
fn own(cut: &Cut, away: &Away) -> Option<String> {
    away.direct.as_ref()?;
    Some(Given::of(cut.number).ok()?.address.to_string())
}

/// The same for the one who is asked.
fn words(own: &Option<String>) -> Vec<&str> {
    own.iter().flat_map(|own| ["--own", own]).collect()
}

/// Those of its connections of which the valve does not know: somebody has come
/// to its own address. By the original's it may know some that it never had: they
/// are the original's, and it only waits for their end. When the valve knows
/// nobody any more, the copy itself leaves these out.
fn known_to_the_copy<'a>(away: &'a Away, has: &'a HashSet<Flow>) -> impl Iterator<Item = &'a Flow> {
    let (address, all) = (away.doors.address, away.is_alone());
    has.iter()
        .filter(move |flow| away.is_clients(flow) && (all || *flow.machine.ip() != address))
}

/// How many are connected to the copy, as far as that is known, once those are
/// forgotten that have been over for so long.
fn at_the_copy(cut: &Cut, away: &Away, over: Duration, state: &State) -> Result<usize> {
    let left = valve::weed(cut.number, over)?;
    // Not all of them come by here, nor does what they say at their end.
    Ok(match (&away.direct, state) {
        (Some(_), State::Has(all, _)) => {
            let known = valve::flows(cut.number)?.into_iter();
            let known = known.filter(|flow| all.contains(flow) && away.is_clients(flow));
            known.count() + known_to_the_copy(away, all).count()
        }
        (Some(_), State::Lost) => 0,
        _ => left,
    })
}

/// The same, for whoever asks: less those who have only begun by way of the
/// original. They have come directly since, or are never heard of again, and the
/// copy forgets that within a minute.
fn are_connected(cut: &Cut, away: &Away, over: Duration, state: &State) -> Result<usize> {
    let left = at_the_copy(cut, away, over, state)?;
    let (Some(_), State::Has(all, begins)) = (&away.direct, state) else {
        return Ok(left);
    };
    let stand: HashSet<Flow> = valve::standing(cut.number)?.into_iter().collect();
    let known = valve::flows(cut.number)?.into_iter();
    let begun = known.filter(|flow| {
        away.is_clients(flow)
            && all.contains(flow)
            && (begins.contains(flow) || !stand.contains(flow))
    });
    Ok(left.saturating_sub(begun.count()))
}

/// How the copy is, as far as that can be told from here.
enum State {
    /// It runs, and has these connections. Of some of them, which are named again, it
    /// has only heard that somebody begins. Those who seem to do so by its own address are
    /// only named there: a stray segment begins a connection as well, and he whose address
    /// it bears may be connected to the original.
    Has(HashSet<Flow>, HashSet<Flow>),
    /// What it had is gone: it has been stopped, or has started again.
    Lost,
    /// It does not run just now, but has everything.
    Rests,
    /// It does not answer, nor does Virtax know why.
    Unknown,
}

fn state(cut: &Cut, away: &Away) -> State {
    let Some(copy) = &away.copy else {
        return State::Lost;
    };
    let own = own(cut, away);
    let mut still = [&["still"][..], &words(&own)].concat();
    if away.is_alone() {
        still.extend(["--direct", &away.place]);
    }
    if away.keeps {
        still.extend(["--given", &away.place]);
    }
    if let Ok(said) = away.ask_of(copy, TO_SAY, &still) {
        let said = said.ok();
        let said = said.map(|said| serde_json::from_str::<Option<Vec<(Flow, bool)>>>(&said));
        let own = own.and_then(|own| own.parse::<Ipv4Addr>().ok());
        let is_led = |(flow, begins): &&(Flow, bool)| !begins || Some(*flow.machine.ip()) != own;
        return match said {
            Some(Ok(Some(all))) => State::Has(
                all.iter().filter(is_led).map(|one| one.0).collect(),
                all.iter().filter(|one| one.1).map(|one| one.0).collect(),
            ),
            Some(Ok(None)) => State::Lost,
            _ => State::Unknown,
        };
    }
    match vx::phase(copy).as_ref().map(Option::as_deref) {
        Ok(None | Some("stopped")) => State::Lost,
        Ok(Some("running")) | Err(_) => State::Unknown,
        Ok(Some(_)) => State::Rests,
    }
}

/// Whether what the copy had is gone, and nobody new gets to it either.
pub fn is_lost(cut: &Cut, away: &Away) -> bool {
    matches!(state(cut, away), State::Lost)
}

/// Says how a split is.
pub fn describe(cut: &Cut, away: &Away) -> Result<()> {
    let state = state(cut, away);
    let left = are_connected(cut, away, LAST_WORDS, &state)?;
    let copy = away.copy.as_deref().unwrap_or_default();
    let how = match (state, away.drains || away.past, &away.next) {
        (State::Lost, ..) => "is over: its copy does not run, or has started again".to_owned(),
        (State::Rests, ..) => "waits for its copy, which does not run now".to_owned(),
        (_, true, _) => "ends when nobody is connected to its copy".to_owned(),
        (_, false, Some(next)) => next.how(),
        (_, false, None) => "stands".to_owned(),
    };
    let still = match (&away.stays, &away.from) {
        (Some(_), Some(worker)) => format!(", which is still on {worker}"),
        _ => String::new(),
    };
    say!(
        "cut {}: the split of {} {how}, {} at the copy {copy}{still}; `cleave drain {}` ends it",
        cut.number,
        cut.machine,
        some(left),
        cut.number
    );
    Ok(())
}

/// Whether the original is there for whoever is sent to it from outside: it runs,
/// and somebody serves there. Once it has been started again its tap is another
/// one, and nobody is divided by that any more, but he gets in. Nothing: it does
/// not say so.
pub fn serves(cut: &Cut, away: &Away) -> Option<bool> {
    match vx::runs(&cut.machine) {
        Ok(true) => vx::serves(&cut.machine, &away.doors.ports).ok(),
        runs => runs.ok(),
    }
}

/// Finishes or undoes what a killed split left, and stays with one that stands
/// for as long as it does, if asked to.
pub fn settle(cut: &Cut, away: &Away, stay: bool) -> Result<()> {
    if away.cleared {
        return clean(cut, away);
    }
    if valve::owner(cut.number)? != Some(Owner::Copy) {
        let given = away.direct.as_ref().and_then(|direct| direct.given);
        let Some(copy) = given else {
            return undo(cut, away);
        };
        valve::regain(cut.number, away.doors.address, copy, away.is())?;
        is_done(cut, |away| {
            if let Some(direct) = &mut away.direct {
                direct.alone = true;
            }
        })?;
        note!("this worker has started again; whoever comes from outside is with the copy still");
        let cut = Cut::read(cut.number)?.context("somebody else has ended it")?;
        return settle(&cut, &cut.work.split, stay);
    }
    after(cut, away, None, None)?;
    if stay {
        return tend(cut);
    }
    if let (Some(_), Some(copy), false) = (&away.direct, &away.copy, away.drains) {
        let has_original = away.is_for_all()
            && (valve::are_there(cut.number)?.0 || serves(cut, away).unwrap_or(true));
        let is = Edge::of(away, has_original, true);
        // Whoever stays with it tries it again.
        let nobody = &HashSet::new();
        if let Err(error) = lead(cut, copy, is, nobody, vec![], pins::now(), None) {
            note!("leading those from outside to the copy: {error:#}");
        }
    }
    cut.come_after()
}

/// How often it is looked whether the original serves, once it is not where it was.
const TO_START: Duration = Duration::from_secs(2);
/// How often it is looked who else could come to the copy directly.
const AT_THE_EDGE: Duration = Duration::from_secs(30);
/// The same while the original waits for them, to be stopped.
const SOON: Duration = Duration::from_secs(5);
/// How often, each time, those are asked something who have not come so yet.
const TO_ASK: u32 = 4;

/// What the edge has been told, and what it has said.
#[derive(Default)]
struct Told {
    last: Option<(Edge, Instant)>,
    with: Vec<Caller>,
    /// Whom the copy did not know the last time.
    unknown: Vec<Caller>,
    /// Whether the copy is there, once that is known.
    has_copy: Option<bool>,
    is_deaf: bool,
    /// How often those are still asked who have not come directly.
    asks: u32,
}

impl Told {
    /// Tells the edge what has changed, and now and then who has come since. If
    /// that does not work it is done again.
    fn again(&mut self, cut: &Cut, away: &Away, has_original: bool, state: &State, asked: u64) {
        let Some(copy) = &away.copy else { return };
        self.has_copy = match state {
            State::Has(..) => Some(true),
            State::Lost | State::Rests => Some(false),
            State::Unknown => self.has_copy,
        };
        let [with, without] = [true, false].map(|has| Edge::of(away, has_original, has));
        let is = match self.has_copy {
            Some(true) => with,
            Some(false) => without,
            None if with == without => with,
            // Whoever stayed with it before has said something there, and that holds
            // until the copy has been heard.
            None => return,
        };
        let is_new = self.last.is_none_or(|(before, _)| before != is);
        let mut unknown = match state {
            State::Has(all, begins) => {
                let all: HashSet<(SocketAddrV4, u16)> = all
                    .iter()
                    .chain(begins)
                    .map(|flow| (flow.peer, flow.machine.port()))
                    .collect();
                let has = |one: &Caller| {
                    let port = away.behind(one);
                    port.is_some_and(|port| all.contains(&(one.address, port)))
                };
                self.with.iter().filter(|one| !has(one)).copied().collect()
            }
            State::Lost => self.with.clone(),
            _ => vec![],
        };
        // One who went just as the edge was told of him is to be forgotten there
        // before new ones are the original's again.
        let often = match away.next.as_deref() {
            Some(next) if next.is_about_to_stop() || !unknown.is_empty() => SOON,
            _ => AT_THE_EDGE,
        };
        // If the copy is gone whoever is led there speaks to nobody, until the edge has
        // forgotten him. Who that is it says only when it is asked for the first time.
        let is_left = matches!(state, State::Lost) && !self.with.is_empty();
        let is_time = is_left || self.last.is_none_or(|(_, at)| at.elapsed() >= often);
        if is_new && !is_time && !matches!(state, State::Lost) {
            // At once, and everything else when it is time.
            if self.has_heard(say(away, is)) {
                self.last = self.last.map(|(_, at)| (is, at));
            }
            return;
        }
        if !is_new && !(is_time && matches!(state, State::Has(..) | State::Lost)) {
            return;
        }
        let none = HashSet::new();
        let has = match state {
            State::Has(all, _) => all,
            _ => &none,
        };
        let gone = |one: &Caller| matches!(state, State::Lost) || self.unknown.contains(one);
        let gone: Vec<Caller> = unknown.iter().filter(|one| gone(one)).copied().collect();
        unknown.retain(|one| !gone.contains(one));
        let asked = match state {
            State::Lost => pins::now(),
            _ => asked,
        };
        if self.has_heard(lead(cut, copy, is, has, gone, asked, None)) {
            self.unknown = unknown;
            self.last = Some((is, Instant::now()));
            self.asks = match state {
                State::Has(..) if !self.with.is_empty() => TO_ASK,
                _ => 0,
            };
        }
    }

    /// Whether the edge has been told, and then who it says is with the copy.
    fn has_heard(&mut self, said: Result<Vec<Caller>>) -> bool {
        match said {
            Ok(with) => {
                self.with = with;
                self.is_deaf = false;
                return true;
            }
            Err(error) if !self.is_deaf => {
                note!("telling the edge: {error:#}");
                self.is_deaf = true;
            }
            Err(_) => {}
        }
        false
    }

    /// Those who are led to the copy, if everybody new is as well, and since
    /// before they were asked for.
    fn all_led(&self) -> Option<&[Caller]> {
        let (is, _) = self.last?;
        (is.shared && is.alone && !self.is_deaf).then_some(&self.with)
    }

    /// Whether the edge knows that whoever comes is the original's.
    fn is_for_the_original(&self) -> bool {
        self.last.is_some_and(|(is, _)| !is.shared && !is.alone)
    }

    /// Whether the edge knows that nobody new is for the copy.
    fn is_closed(&self) -> bool {
        self.last.is_some_and(|(is, _)| !is.shared)
    }

    /// Whoever has not come directly yet may have nothing to say, and is asked
    /// something: again and again, as one question may be lost, but nobody waits
    /// for the answer here.
    fn ask(&mut self, away: &Away) {
        if self.asks > 0 {
            self.asks = match away.are_late() {
                Ok(late) if late.is_empty() => 0,
                _ => self.asks - 1,
            };
        }
    }
}

/// Stays with a split until its copy is not needed any more, and removes it.
fn tend(cut: &Cut) -> Result<()> {
    let (mut is_shared, mut is_lost) = (true, false);
    let mut asked: Option<Instant> = None;
    let mut unknown = BTreeSet::new();
    let (mut told, mut is_served) = (Told::default(), true);
    let mut looked: Option<Instant> = None;
    let mut moves = Instant::now();
    let mut goes = Goes::default();
    loop {
        // Whoever wants it to end writes that there.
        let now_is = Cut::read(cut.number)?.context("somebody else has ended it")?;
        let away = &now_is.work.split;
        let (has_original, has_copy) = valve::are_there(cut.number)?;
        // One that is to start again is away for a while, and those who come go on being
        // the copy's: its new tap has the valve before it says anything.
        let stands = has_copy && (has_original || away.next.is_some());
        let has_enough = away.has_enough();
        let is_between = away.next.as_deref().is_some_and(Next::is_between);
        let is_over = (away.drains || is_lost) && !is_between;
        if is_over && has_original && away.next.as_deref().is_some_and(|next| next.afresh) {
            begins_anew(cut, away)?;
        }
        if has_enough {
            // At once: whoever comes is the original's, and its tap may have the valve.
            valve::unshare(cut.number)?;
            is_shared = false;
        }
        if is_over {
            valve::speaks_again(cut.number)?;
        }
        if away.next.is_some() && !has_original && valve::has_another(&away.tap, cut.number)? {
            // Somebody else has started it again, or this worker has.
            valve::Guard::ready()?.put(&away.tap, cut.number, &replaced(cut))?;
        }
        let is_time = asked.is_none_or(|at| at.elapsed() >= NOW_AND_THEN);
        let is_urgent = away.next.as_deref().is_some_and(Next::is_about_to_stop);
        let then = pins::now();
        let state = if away.drains || is_urgent || is_time || is_shared && !stands {
            asked = Some(Instant::now());
            state(cut, away)
        } else {
            State::Unknown
        };
        match &state {
            State::Lost if !is_lost => {
                valve::unshare(cut.number)?;
                valve::lose(&valve::flows(cut.number)?, u64::MAX)?;
                (is_shared, is_lost) = (false, true);
                note!(
                    "the copy has been stopped or has started again: what it had is over, and \
                     whoever comes goes to the original"
                );
            }
            State::Has(all, _) => {
                if away.is_alone() {
                    know(cut, away, all)?;
                }
                unknown = forget_unknown(cut, all, &unknown, then)?;
                if is_shared && !stands {
                    // By the original's tap nobody comes any more. Those from
                    // outside may still come directly.
                    valve::unshare(cut.number)?;
                    is_shared = false;
                    if away.direct.is_none() {
                        note!(
                            "one of the two is not here any more: nobody new is sent to the copy"
                        );
                    }
                } else if !is_shared && stands && away.shared && !has_enough {
                    share(cut, away)?;
                    is_shared = true;
                    if away.next.is_none() {
                        note!("the copy is there again");
                    }
                }
            }
            _ if is_shared && (!stands || matches!(state, State::Rests)) => {
                valve::unshare(cut.number)?;
                is_shared = false;
                note!("one of the two does not run any more: nobody new is sent to the copy");
            }
            _ => {}
        }
        if let Some(direct) = &away.direct {
            if away.next.is_some() {
                is_served = away.is_for_all();
            } else if has_original {
                (is_served, looked) = (true, None);
            } else if looked.is_none_or(|at| at.elapsed() >= TO_START) {
                looked = Some(Instant::now());
                is_served = serves(cut, away).unwrap_or(is_served);
            }
            told.again(cut, away, is_served, &state, then);
            if away.next.as_deref().is_some_and(Next::is_news) && told.is_for_the_original() {
                is_done(cut, |away| {
                    if let Some(next) = &mut away.next {
                        next.is_known();
                    }
                })?;
            }
            if !away.drains {
                told.ask(away);
            } else if !direct.closed && told.is_closed() {
                is_done(cut, |away| {
                    if let Some(direct) = &mut away.direct {
                        direct.closed = true;
                    }
                })?;
            }
        }
        if let Some(next) = &away.next {
            let seen = Seen {
                has: match &state {
                    State::Has(all, _) => Some(all),
                    _ => None,
                },
                is_lost,
                asked: then,
                led: told.all_led(),
            };
            goes.on(cut, away, next, &seen)?;
            if goes.is_further {
                continue;
            }
        }
        // While the original starts again there is something else to do.
        if away.stays.is_some() && !is_between && !away.drains && moves.elapsed() >= TO_MOVE {
            goes_after_all(cut, away)?;
            moves = Instant::now();
        }
        let over = if away.drains {
            LAST_WORDS_NOW
        } else {
            LAST_WORDS
        };
        let left = at_the_copy(cut, away, over, &state)?;
        // The copy goes by itself if somebody serves instead.
        if let Some(next) = &away.next
            && !away.drains
            && (next.is_trusted() || away.past)
            && (is_lost || left == 0 && matches!(&state, State::Has(..)))
        {
            is_done(cut, |away| away.drains = true)?;
            continue;
        }
        if away.drains && !away.next.as_deref().is_some_and(Next::is_between) {
            let is_late = |more| away.until.is_some_and(|until| until + more <= now());
            // Until the edge knew of it somebody may have come who was not there yet
            // when the copy was asked.
            let is_closed = away.direct.as_ref().is_none_or(|direct| direct.closed);
            let has_none = match &state {
                // Of what is said to it after its answer to somebody who begins something may
                // have been lost, and he believes that he is connected.
                State::Has(_, begins) => {
                    let is_led = |flow: &Flow| away.is_led(flow, &told.with);
                    is_closed && left == 0 && !begins.iter().any(is_led)
                }
                State::Lost => left == 0,
                // Of those who come directly only the copy knows.
                _ => left == 0 && away.direct.is_none(),
            };
            if (has_none || is_late(TO_HEAR_IT)) && !starts_again(cut) {
                return end(cut, away);
            }
            if let Some(copy) = away.copy.as_deref().filter(|_| is_late(0)) {
                let own = own(cut, away);
                let _ = away.ask_of(copy, LONG, &[&["close"][..], &words(&own)].concat());
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Moves a copy for which there was no room before, unless somebody else has done that since.
fn goes_after_all(cut: &Cut, away: &Away) -> Result<()> {
    let (Some(worker), Some(copy)) = (&away.stays, &away.copy) else {
        return Ok(());
    };
    let is_here = vx::is_on(copy, away.from.as_deref().unwrap_or_default());
    if is_here.unwrap_or(true) && vx::go(copy, worker).is_err() {
        return Ok(());
    }
    note!("the copy has left this worker");
    is_done(cut, |away| away.stays = None)
}

/// The original goes on as it is, and does not start again after all. It believes that it
/// has the connections with other machines on which the copy has gone on, and nobody would
/// answer it there: they are over for it, and its server makes new ones.
fn begins_anew(cut: &Cut, away: &Away) -> Result<()> {
    // If somebody has started it again it has none of them, and may have others by the
    // same ports.
    if !valve::is_another(cut.number)? {
        let part = ["part", &away.place, "--at-once"];
        if let Err(error) = away.ask(&cut.machine, LONG, &part).flatten()
            && vx::runs(&cut.machine)?
            && !vx::lacks(&cut.machine, &away.place)?
        {
            note!("ending at the original what it had with other machines: {error:#}");
        }
        note!(
            "the original goes on without having started again: what it was doing when it was \
             copied it may do once more, though the copy has done it"
        );
    }
    is_done(cut, |away| {
        if let Some(next) = &mut away.next {
            next.afresh = false;
        }
    })
}

/// Forgets the connections of which the copy knows nothing, though the client
/// has never said that they are over: he is gone, or never came all the way.
/// One that begins just now may not have reached it yet, so it is asked twice. Nor
/// does it count if he has said since then that he begins: what the copy says is from
/// before that. Gives those that it did not know this time.
fn forget_unknown(
    cut: &Cut,
    has: &HashSet<Flow>,
    before: &BTreeSet<(Flow, u32)>,
    asked: u64,
) -> Result<BTreeSet<(Flow, u32)>> {
    let mut unknown = valve::open(cut.number)?;
    unknown.retain(|(flow, _)| !has.contains(flow));
    let (gone, unknown): (BTreeSet<_>, _) =
        unknown.into_iter().partition(|one| before.contains(one));
    let gone: Vec<Flow> = gone.into_iter().map(|(flow, _)| flow).collect();
    valve::lose(&gone, asked)?;
    Ok(unknown)
}

/// Whoever stayed with it may have ended with the worker, or been killed.
pub fn look_after(number: u32) -> Result<()> {
    if let Some(own) = cut::free(number)? {
        cut::settle_one(number, &own, false)?;
    }
    Ok(())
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
