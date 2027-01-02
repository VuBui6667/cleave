//! Who stays with a split: finishes or undoes what a killed one has left, tells the edge what
//! changes, and ends it when nobody needs the copy any more.

use std::collections::{BTreeSet, HashSet};
use std::net::SocketAddrV4;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::after::{after, know, replaced, share, starts_again};
use super::end::{clean, end, undo};
use super::lead::{Edge, lead, say};
use super::state::{State, at_the_copy, own, serves, state, words};
use super::{Away, LAST_WORDS_NOW, LONG, is_done, now};
use crate::cut::{self, Cut};
use crate::edge::Caller;
use crate::pins;
use crate::replace::{Goes, Next, Seen};
use crate::valve::{self, Flow, LAST_WORDS, Owner};
use crate::vx;

/// How often a copy is asked whom it has.
const NOW_AND_THEN: Duration = Duration::from_secs(5);
/// How long after the time that they had, in seconds, those may still take whose
/// connections have been ended.
const TO_HEAR_IT: u64 = 10;
/// How often it is tried to move a copy for which there was no room on the other worker.
pub(super) const TO_MOVE: Duration = Duration::from_secs(30);
/// How often it is looked whether the original serves, once it is not where it was.
const TO_START: Duration = Duration::from_secs(2);
/// How often it is looked who else could come to the copy directly.
const AT_THE_EDGE: Duration = Duration::from_secs(30);
/// The same while the original waits for them, to be stopped.
const SOON: Duration = Duration::from_secs(5);
/// How often, each time, those are asked something who have not come so yet.
const TO_ASK: u32 = 4;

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

/// Whoever stayed with it may have ended with the worker, or been killed.
pub fn look_after(number: u32) -> Result<()> {
    if let Some(own) = cut::free(number)? {
        cut::settle_one(number, &own, false)?;
    }
    Ok(())
}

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
