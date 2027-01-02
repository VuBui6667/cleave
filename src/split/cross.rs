//! Up to the decision: everybody is held, the copy is made, and it is asked whom it has.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};

use super::lead::{doors, taps, teach};
use super::may::{Unled, finish, may_divide, may_go_along, may_have_its_own, may_stop};
use super::{A_WHILE, Away, LONG, Order, SHORT, TO_FINISH, some, with};
use crate::clients;
use crate::cut::{Clock, Cut, step};
use crate::edge;
use crate::held::{Fenced, Held};
use crate::pins;
use crate::reach;
use crate::valve::{self, Doors, Flow, Until};
use crate::vx::{self, Machine};

/// How often a machine is captured at most before anybody waits, and when that was short enough.
const CAPTURES: u32 = 5;
const IS_SHORT: Duration = Duration::from_secs(1);
/// How long a machine is listened to at most, before it is copied.
const LISTEN: Duration = Duration::from_hours(1);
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

/// Up to the decision, and the decision. Gives those who wait for an order to lead whoever comes
/// from outside, if the copy can be reached by them at once.
pub(super) fn cross(
    order: &Order,
    clock: &Clock,
    cut: &mut Cut,
    machine: &Machine,
) -> Result<Option<Soon>> {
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
pub(super) struct Soon {
    pub(super) machines: Vec<vx::One>,
    pub(super) edges: edge::Ready,
    pub(super) workers: edge::Ready,
    /// The copy knows that these may come directly.
    pub(super) told: HashSet<Flow>,
}

impl There {
    pub(super) fn on(worker: &str) -> Self {
        Self {
            worker: worker.to_owned(),
            begun: None,
            soon: None,
        }
    }

    /// Once nobody speaks: whoever begins after that is not among those who are led.
    pub(super) fn begin(&mut self, cut: &Cut) {
        if cut.work.split.direct.is_some() {
            let number = cut.number;
            self.begun = Some(thread::spawn(move || Soon::of(number)));
        }
    }

    /// Those of whom the copy is told that they may come directly.
    pub(super) fn told(&mut self, cut: &Cut) -> Result<HashSet<Flow>> {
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
    pub(super) fn of(number: u32) -> Result<Self> {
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
