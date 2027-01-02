//! The end of a split: nothing leads to the copy any more, and it is removed, or kept if it has
//! written something that is nowhere else.

use std::thread;
use std::time::Instant;

use anyhow::{Context, Result, ensure};

use super::after::starts_again;
use super::state::words;
use super::{A_WHILE, Away, LONG, is_done};
use crate::clients;
use crate::cut::{Cut, Kept, step};
use crate::edge;
use crate::pins;
use crate::valve::{self, Given, Owner};
use crate::vx;

/// Before the decision: nothing has been.
pub(super) fn undo(cut: &Cut, away: &Away) -> Result<()> {
    if valve::owner(cut.number)? == Some(Owner::Nobody) {
        valve::home(cut.number)?;
    }
    valve::ask_now(&away.doors, 0, 0)?;
    valve::stay_after_all(cut.number)?;
    clean(cut, away)
}

/// Nobody needs the copy any more.
pub(super) fn end(cut: &Cut, away: &Away) -> Result<()> {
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

pub(super) fn clean(cut: &Cut, away: &Away) -> Result<()> {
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
