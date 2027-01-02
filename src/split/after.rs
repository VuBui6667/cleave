//! After the decision: what follows from it in the two machines, in the valve and at the edge. All
//! of it may be done again, by whoever comes after a crash.

use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

use super::cross::Soon;
use super::lead::{Edge, are_direct, go_far, lead};
use super::state::{State, is_lost, state};
use super::tend::TO_MOVE;
use super::{Away, LONG, is_done, some, stands};
use crate::cut::{self, Clock, Cut, step};
use crate::pins;
use crate::valve::{self, Flow, Given, ways};
use crate::vx;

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

/// After the decision. May be done twice.
pub(super) fn after(
    cut: &Cut,
    away: &Away,
    clock: Option<&Clock>,
    soon: Option<Soon>,
) -> Result<()> {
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
pub(super) fn share(cut: &Cut, away: &Away) -> Result<()> {
    if away.next.is_some() {
        valve::expect_all(cut.number, &away.doors)?;
    }
    valve::share(cut.number, &away.doors)
}

/// Those of the same machine that were begun before this one, and are still there: each has
/// a copy with the clients of an older version.
pub(super) fn older(cut: &Cut) -> Vec<Cut> {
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
pub(super) fn starts_again(cut: &Cut) -> bool {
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
pub(super) fn know(cut: &Cut, away: &Away, has: &HashSet<Flow>) -> Result<()> {
    let begun = |flow: &&Flow| !away.is_clients(flow) && *flow.machine.ip() == away.doors.address;
    let begun: Vec<Flow> = has.iter().filter(begun).copied().collect();
    valve::know(cut.number, &begun, &away.others)
}
