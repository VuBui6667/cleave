//! `cleave split`: a machine divides. A part of those who are connected goes on
//! with a copy of it, on their open connections, and whoever comes later goes
//! to one or the other.
//!
//! The decision is one write into the valve, as with `lift`. What comes after it
//! can be done by whoever finds it there, and again: so the one who stays with
//! the copy, and removes it when it is not needed any more, is the same who
//! comes after a crash.

use std::collections::{BTreeSet, HashSet};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::clients::{Chosen, Who};
use crate::cut::{self, Clock, Cut, Work, step};
use crate::far;
use crate::held::Held;
use crate::lift::errand;
use crate::valve::{self, Doors, Flow, Given, Owner, ways};
use crate::vx::{self, Machine};

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(5);
/// The live move reads all of the copy's memory, and so does the copy itself when
/// it wakes. Those whom it has been given would wait for both, so they are
/// served once before, if they want something.
const TO_SERVE: Duration = Duration::from_secs(5);
/// How long after its end something may still be said on a connection.
const LAST_WORDS: Duration = Duration::from_secs(60);
/// The same while the copy is only waited for.
const LAST_WORDS_NOW: Duration = Duration::from_secs(3);
/// How often a copy is asked whom it has.
const NOW_AND_THEN: Duration = Duration::from_secs(5);
/// How long it may take to say so.
const TO_SAY: Duration = Duration::from_secs(10);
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
    /// Give up, and leave everything as it was, when the connections have been
    /// held for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    patience: u64,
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

/// What one who comes after has to know.
#[derive(Serialize, Deserialize)]
pub struct Away {
    #[serde(flatten)]
    doors: Doors,
    /// New connections go to both.
    shared: bool,
    /// Where this program is, inside the machine and its copy.
    place: String,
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
    /// What the copy may send to the outside, as the original may, if it has yet
    /// to be told so: until the decision it may send nothing.
    #[serde(default)]
    sends: Vec<String>,
    /// The copy is to go when nobody needs it any more.
    #[serde(default)]
    drains: bool,
    /// When that is at the latest, in seconds since 1970.
    #[serde(default)]
    until: Option<u64>,
}

impl Away {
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

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map(|now| now.as_secs()).unwrap_or_default()
}

pub fn split(order: &Order) -> Result<()> {
    let clock = Clock::start();
    // SAFETY: geteuid has no conditions.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "split works on the worker's network, and has to run as root"
    );
    let machine = Machine::running(&order.machine)?;
    ensure!(
        valve::is_here(&valve::tap_name("virtax-x", &machine.id, &machine.net)),
        "the machine runs on {}, and split has to run there",
        machine.worker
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
    let since = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let ports: BTreeSet<u16> = order.port.iter().copied().collect();
    let away = Away {
        doors: Doors {
            address: machine.address,
            ports: ports.into_iter().collect(),
            together: order.who.together,
        },
        place: format!("/var/lib/cleave/split-{}", since.as_millis()),
        shared: order.who.peer.is_empty(),
        copy: None,
        then: order.then.clone(),
        to: order.to.clone(),
        sends: machine.sends()?,
        drains: false,
        until: None,
    };
    if away.shared {
        valve::has_room(&away.doors)?;
    }
    let (mut cut, _own) = Cut::begin(&machine.id, Work::Split(away))?;
    step("journal");
    let crossed = cross(order, &clock, &mut cut, &machine);
    let away = what(&cut);
    if let Err(error) = crossed {
        return Err(match undo(&cut, away) {
            Ok(()) => {
                error.context("nothing has changed: everybody stays connected to the original")
            }
            Err(open) => error.context(cut.stays_open(&open)),
        });
    }
    after(&cut, away, Some(&clock))
        .map_err(|open| anyhow!("the machine is divided; {}", cut.stays_open(&open)))?;
    step("ended");
    clock.say(match away.shared {
        true => "divided: whoever comes from now on goes to one of the two".to_owned(),
        false => "divided: whoever comes from now on goes to the original".to_owned(),
    });
    say!(
        "it stays so until `cleave drain {}`, which removes the copy when nobody is connected to it",
        cut.number
    );
    Ok(())
}

/// Whether a machine is the copy of this split.
fn is_copy_of(cut: &Cut, machine: &str) -> bool {
    matches!(&cut.work, Work::Split(away) if away.copy.as_deref() == Some(machine))
}

fn what(cut: &Cut) -> &Away {
    match &cut.work {
        Work::Split(away) => away,
        _ => unreachable!("it is a split"),
    }
}

/// Up to the decision, and the decision.
fn cross(order: &Order, clock: &Clock, cut: &mut Cut, machine: &Machine) -> Result<()> {
    let away = what(cut);
    let (id, name) = (&*cut.machine, &*cut.name);
    let tap = &valve::tap_name("virtax-x", id, &machine.net);
    vx::bring(id, &away.place, "")?;
    may_divide(order, clock, &away.choose(id, &order.who)?)?;
    if order.to.is_some() {
        away.ask(id, LONG, &["can-go-far"])
            .flatten()
            .context("no way leads to the copy on another worker")?;
    }
    valve::sweep();
    valve::guard_original(tap)?;
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connections with it.
    let keep = ["keep", &machine.address.to_string(), &away.place];
    errand(id, &away.place, LONG, &keep)
        .flatten()
        .context("giving the machine its address a second time")?;
    // One capture while everything runs, so that the next has little to save.
    let first = vx::make(&["machine", "capture", id, "--name", name])?;
    vx::run(&["point", "wait", &first])?;
    clock.say("ready to hold");
    step("ready");

    // Others may have come meanwhile, and some have gone.
    let chosen = away.choose(id, &order.who)?;
    let flows: &[Flow] = &chosen.leave;
    ensure!(!flows.is_empty(), "nobody of them is connected any more");
    may_have_its_own(order, &chosen)?;
    let patience = Duration::from_secs(order.patience);
    if !chosen.homes.is_empty() {
        valve::expect(cut.number, &away.doors, &chosen.homes)?;
    }
    let held = Held::begin(cut.number, tap, flows, patience)?;
    let mut many = flows.len();
    if !chosen.homes.is_empty() {
        // From now on nobody comes from their addresses, but one may have.
        let all = away.ask_of(id, held.left(), &["again", &away.place])??;
        let all: Vec<Flow> = serde_json::from_str(&all)?;
        let more: Vec<Flow> = all.into_iter().filter(|one| !flows.contains(one)).collect();
        valve::hold_more(cut.number, &more)?;
        many += more.len();
    }
    clock.say(format!(
        "held: nobody speaks on {}, the other {} go on",
        some(many),
        chosen.all - flows.len()
    ));
    step("held");
    let (copy, came) = hand_over(order, clock, cut, machine, &held).map_err(|error| {
        if held.left().is_zero() {
            anyhow!("the copy was not ready within {} s", order.patience)
        } else {
            error
        }
    })?;
    clock.say(format_args!(
        "given to the copy {copy}: {}, held for {} ms",
        some(came),
        held.since.elapsed().as_millis()
    ));
    step("given");
    Ok(())
}

/// Says what follows from it that there are two of the servers, or refuses.
fn may_divide(order: &Order, clock: &Clock, chosen: &Chosen) -> Result<()> {
    if chosen.leave.is_empty() {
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
        if !server.asks.is_empty() {
            let asks = server.asks.join(", ");
            note!("{who} is itself connected to {asks}: the copy has to connect again");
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
fn hand_over(
    order: &Order,
    clock: &Clock,
    cut: &mut Cut,
    machine: &Machine,
    held: &Held,
) -> Result<(String, usize)> {
    let away = what(cut);
    let name = &*cut.name;
    let point = vx::make(&["machine", "capture", &cut.machine, "--name", name])?;
    vx::run(&["point", "wait", &point])?;
    step("captured");
    let fenced = held.copy(clock, machine, &point, name, &machine.network)?;
    let copy = &fenced.copy;
    let (address, own) = (away.doors.address.to_string(), copy.address.to_string());
    let left = (held.left().as_secs() + 1).to_string();
    let take = ["take", &away.place, "--address", &address, "--own", &own];
    let take = [&take[..], &["--patience", &left]].concat();
    let came = vx::until(held.left(), SHORT, || {
        away.ask(&copy.id, held.left(), &take)
    })
    .context("the copy does not answer")??;
    let came: usize = came.parse()?;
    ensure!(came > 0, "nobody of them is connected any more");
    if let Some(first) = &order.first {
        vx::inside(&copy.id, first).context("what the copy does first")?;
    }
    if let Work::Split(away) = &mut cut.work {
        away.copy = Some(copy.id.clone());
    }
    cut.write()?;
    step("checked");
    Ok((held.give(fenced)?, came))
}

/// Writes into the journal that something is done which must not be done again.
fn is_done(cut: &Cut, change: impl FnOnce(&mut Away)) -> Result<()> {
    let done = Cut::change(cut.number, |cut| {
        if let Work::Split(away) = &mut cut.work {
            change(away);
        }
        Ok(())
    });
    done?.context("somebody else has ended it")
}

/// From now on the copy is reached as one machine reaches another. Everybody
/// speaks meanwhile.
fn go_far(cut: &Cut, away: &Away, copy: &str) -> Result<()> {
    let all = ways::understand(cut.number)?;
    let all: Vec<String> = all
        .iter()
        .map(|(flow, way)| format!("{flow} {way}"))
        .collect();
    vx::write(
        copy,
        &format!("{}/{}", away.place, far::FILE),
        &all.join("\n"),
    )?;
    let (address, own) = (
        away.doors.address.to_string(),
        Given::of(cut.number)?.address.to_string(),
    );
    let go = ["go-far", &away.place, "--address", &address, "--own", &own];
    away.ask(copy, LONG, &go)??;
    step("understood");
    ways::take(cut.number)?;
    step("far");
    Ok(())
}

/// After the decision. May be done twice.
fn after(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    Given::of(cut.number)?.is_its_own()?;
    // At the original those who have left are gone, as they are for whoever
    // serves them there.
    let leave = ["leave", &away.place];
    match away.ask_of(&cut.machine, LONG, &leave).flatten() {
        Ok(stay) if away.doors.together => {
            valve::stay(&away.doors, &serde_json::from_str::<Vec<_>>(&stay)?)?;
        }
        Err(error) if vx::runs(&cut.machine)? => {
            return Err(error.context("ending at the original who has left"));
        }
        _ => {}
    }
    let to = away.to.as_deref().zip(away.copy.as_deref());
    let to = to.filter(|_| !away.drains);
    if let Some((_, copy)) = to
        && !ways::are_taken(cut.number)?
    {
        go_far(cut, away, copy).context("leading a way to the copy that goes everywhere")?;
    }
    if away.shared && !away.drains {
        valve::share(cut.number, &away.doors)?;
    }
    if let Some(copy) = &away.copy
        && let Err(error) = away.ask(copy, LONG, &["rest", &away.place]).flatten()
        && vx::runs(copy)?
    {
        return Err(error.context("ending in the copy who has not come"));
    }
    // It is a machine as the original is, and may speak to the same.
    if let Some(copy) = &away.copy
        && !away.sends.is_empty()
    {
        match vx::let_out(copy, &away.sends) {
            Err(error) if vx::runs(copy)? => {
                return Err(error.context("letting the copy speak to the outside"));
            }
            _ => is_done(cut, |away| away.sends = vec![])?,
        }
    }
    if let Some(then) = &away.then {
        // Who is divided stays so, whatever comes of it.
        if let Err(error) = vx::inside(&cut.machine, then) {
            note!("what the original was to do then: {error:#}");
        }
        is_done(cut, |away| away.then = None)?;
    }
    if let Some((worker, copy)) = to {
        let since = Instant::now();
        while !valve::all_are_served(cut.number)? && since.elapsed() < TO_SERVE {
            thread::sleep(Duration::from_millis(50));
        }
        match (vx::go(copy, worker), clock) {
            (Ok(()), Some(clock)) => clock.say(format_args!("the copy runs on {worker}")),
            (Ok(()), None) => {}
            // It is reached all the same, and can go later.
            (Err(error), _) => {
                note!(
                    "the copy stays where it is until `vx machine move {copy} --to {worker}`: {error:#}"
                );
            }
        }
        step("moved");
        valve::sweep();
        is_done(cut, |away| away.to = None)?;
    }
    Ok(())
}

/// Before the decision: nothing has been.
fn undo(cut: &Cut, away: &Away) -> Result<()> {
    if valve::owner(cut.number) == Some(Owner::Nobody) {
        valve::home(cut.number)?;
    }
    clean(cut, away)
}

fn clean(cut: &Cut, away: &Away) -> Result<()> {
    valve::unshare(cut.number)?;
    cut.clean()?;
    if valve::owner(cut.number).is_some() {
        valve::forget(cut.number)?;
    }
    valve::sweep();
    cut.leave(&away.place, away.doors.address)?;
    cut.end()
}

/// Whether a split stands: it is not something that is open.
pub fn stands(cut: &Cut) -> bool {
    matches!(cut.work, Work::Split(_)) && valve::owner(cut.number) == Some(Owner::Copy)
}

/// How the copy is, as far as that can be told from here.
enum State {
    /// It runs, and has these connections.
    Has(HashSet<Flow>),
    /// What it had is gone: it has been stopped, or has started again.
    Lost,
    /// It does not run just now, but has everything.
    Rests,
    /// It does not answer, nor does Virtax know why.
    Unknown,
}

fn state(away: &Away) -> State {
    let Some(copy) = &away.copy else {
        return State::Lost;
    };
    if let Ok(said) = away.ask_of(copy, TO_SAY, &["still"]) {
        let said = said.ok().map(|said| serde_json::from_str(&said));
        return match said {
            Some(Ok(Some(all))) => State::Has(all),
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

/// Says how a split is.
pub fn describe(cut: &Cut, away: &Away) -> Result<()> {
    let left = valve::weed(cut.number, LAST_WORDS)?;
    let copy = away.copy.as_deref().unwrap_or_default();
    let how = match (state(away), away.drains) {
        (State::Lost, _) => "is over: its copy does not run, or has started again",
        (State::Rests, _) => "waits for its copy, which does not run now",
        (_, true) => "ends when nobody is connected to its copy",
        (_, false) => "stands",
    };
    say!(
        "cut {}: the split of {} {how}, {} at the copy {}; `cleave drain {}` ends it",
        cut.number,
        cut.machine,
        some(left),
        copy,
        cut.number
    );
    Ok(())
}

/// Finishes or undoes what a killed split left, and stays with one that stands
/// for as long as it does, if asked to.
pub fn settle(cut: &Cut, away: &Away, stay: bool) -> Result<()> {
    if valve::owner(cut.number) != Some(Owner::Copy) {
        return undo(cut, away);
    }
    after(cut, away, None)?;
    if stay { tend(cut) } else { cut.come_after() }
}

/// Stays with a split until its copy is not needed any more, and removes it.
fn tend(cut: &Cut) -> Result<()> {
    let (mut is_shared, mut is_lost) = (true, false);
    let mut asked: Option<Instant> = None;
    let mut unknown = BTreeSet::new();
    loop {
        // Whoever wants it to end writes that there.
        let now_is = Cut::read(cut.number)?.context("somebody else has ended it")?;
        let Work::Split(away) = &now_is.work else {
            bail!("another cut has its number");
        };
        if away.drains {
            valve::unshare(cut.number)?;
            is_shared = false;
        }
        let stands = valve::stands(cut.number)?;
        let is_time = asked.is_none_or(|at| at.elapsed() >= NOW_AND_THEN);
        let state = if away.drains || is_time || is_shared && !stands {
            asked = Some(Instant::now());
            state(away)
        } else {
            State::Unknown
        };
        match &state {
            State::Lost if !is_lost => {
                valve::unshare(cut.number)?;
                valve::lose(&valve::flows(cut.number)?)?;
                (is_shared, is_lost) = (false, true);
                note!(
                    "the copy has been stopped or has started again: what it had is over, and \
                     whoever comes goes to the original"
                );
            }
            State::Has(all) => {
                unknown = forget_unknown(cut, all, &unknown)?;
                if !is_shared && stands && away.shared && !away.drains {
                    valve::share(cut.number, &away.doors)?;
                    is_shared = true;
                    note!("the copy is there again");
                }
            }
            _ if is_shared && (!stands || matches!(state, State::Rests)) => {
                valve::unshare(cut.number)?;
                is_shared = false;
                note!("one of the two does not run any more: nobody new is sent to the copy");
            }
            _ => {}
        }
        let words = if away.drains {
            LAST_WORDS_NOW
        } else {
            LAST_WORDS
        };
        let left = valve::weed(cut.number, words)?;
        if away.drains {
            let is_late = |more| away.until.is_some_and(|until| until + more <= now());
            let has_none = matches!(&state, State::Has(all) if all.is_empty());
            if left == 0 || has_none || is_late(TO_HEAR_IT) {
                return clean(cut, away);
            }
            if let Some(copy) = away.copy.as_deref().filter(|_| is_late(0)) {
                let _ = away.ask_of(copy, LONG, &["close"]);
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Forgets the connections of which the copy knows nothing, though the client
/// has never said that they are over: he is gone, or never came all the way.
/// One that begins just now may not have reached it yet, so it is asked twice.
/// Gives those that it did not know this time.
fn forget_unknown(
    cut: &Cut,
    has: &HashSet<Flow>,
    before: &BTreeSet<(Flow, u32)>,
) -> Result<BTreeSet<(Flow, u32)>> {
    let mut unknown = valve::open(cut.number)?;
    unknown.retain(|(flow, _)| !has.contains(flow));
    let (gone, unknown): (BTreeSet<_>, _) =
        unknown.into_iter().partition(|one| before.contains(one));
    let gone: Vec<Flow> = gone.into_iter().map(|(flow, _)| flow).collect();
    valve::lose(&gone)?;
    Ok(unknown)
}

pub fn drain(order: &Drain) -> Result<()> {
    let clock = Clock::start();
    let number = order.cut;
    let ends = Cut::change(number, |cut| {
        let stands = stands(cut);
        let Work::Split(away) = &mut cut.work else {
            bail!("cut {number} is not a split");
        };
        ensure!(
            stands,
            "cut {number} is not divided: `cleave settle {number}`"
        );
        away.drains = true;
        // Whoever has been told how long they have, is not told that they have for ever.
        if let Some(within) = order.within {
            away.until = Some(now() + within);
        }
        valve::unshare(number)
    });
    ends?.with_context(|| format!("there is no cut {number}"))?;
    clock.say("whoever comes from now on goes to the original");
    if order.detach {
        return Ok(());
    }
    let mut before = None;
    while Cut::read(number)?.is_some() {
        // Its keeper may have ended with the worker, or been killed.
        if let Some(own) = cut::free(number)? {
            drop(own);
            cut::settle(Some(number))?;
        }
        let left = valve::weed(number, LAST_WORDS_NOW).unwrap_or_default();
        if before != Some(left) && valve::owner(number).is_some() {
            clock.say(format_args!("{} at the copy", some(left)));
            before = Some(left);
        }
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(1) && Cut::read(number)?.is_some() {
            thread::sleep(Duration::from_millis(50));
        }
    }
    clock.say("the copy is removed");
    Ok(())
}
