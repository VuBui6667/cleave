//! How a copy is, and whom it has.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::time::Duration;

use anyhow::Result;

use super::{Away, TO_SAY, some};
use crate::cut::Cut;
use crate::valve::{self, Flow, Given, LAST_WORDS};
use crate::vx;

/// How the copy is, as far as that can be told from here.
pub(super) enum State {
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

pub(super) fn state(cut: &Cut, away: &Away) -> State {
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

/// The copy's own address, if somebody may come by that.
pub(super) fn own(cut: &Cut, away: &Away) -> Option<String> {
    away.direct.as_ref()?;
    Some(Given::of(cut.number).ok()?.address.to_string())
}

/// The same for the one who is asked.
pub(super) fn words(own: &Option<String>) -> Vec<&str> {
    own.iter().flat_map(|own| ["--own", own]).collect()
}

/// Those of its connections of which the valve does not know: somebody has come
/// to its own address. By the original's it may know some that it never had: they
/// are the original's, and it only waits for their end. When the valve knows
/// nobody any more, the copy itself leaves these out.
pub(super) fn known_to_the_copy<'a>(
    away: &'a Away,
    has: &'a HashSet<Flow>,
) -> impl Iterator<Item = &'a Flow> {
    let (address, all) = (away.doors.address, away.is_alone());
    has.iter()
        .filter(move |flow| away.is_clients(flow) && (all || *flow.machine.ip() != address))
}

/// How many are connected to the copy, as far as that is known, once those are
/// forgotten that have been over for so long.
pub(super) fn at_the_copy(cut: &Cut, away: &Away, over: Duration, state: &State) -> Result<usize> {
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
pub(super) fn are_connected(
    cut: &Cut,
    away: &Away,
    over: Duration,
    state: &State,
) -> Result<usize> {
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
