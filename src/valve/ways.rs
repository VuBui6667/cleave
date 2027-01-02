//! The far way to a copy, from the worker's side. By its tap a copy is reached
//! only on this worker. As one machine reaches another it is wherever it is, but
//! then each connection needs something that stands for its client: a port of
//! the original's. The other end is in the copy (`far.rs`).
//!
//! From one way to the other in three steps, during which everybody speaks:
//! first the valve understands both, then the copy answers by the far one, then
//! the valve takes it too. Whoever does this may die in between. So it has a time,
//! by the kernel's own clock: after that new ones come by the copy's tap again, and
//! the steps have to be done anew, for these are not known to the copy.

use std::net::Ipv4Addr;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use aya::Pod;
use aya::maps::{HashMap, MapData};

use super::{BPF_NOEXIST, CUTS, CutValue, FLOWS, Flow, FlowKey, Has, Owner, flows};
use crate::pins::{now, table, turn};

pub const WAYS: &str = "WAYS";
pub const FARS: &str = "FARS";

/// The ports that a machine takes for connections of its own begin after these.
const PORTS: std::ops::Range<u16> = 1024..32768;
/// How long a frame may take through the valve, and longer.
const A_FRAME: Duration = Duration::from_millis(10);
/// The same for this program, from a look at the clock to what follows from it.
const A_LOOK: Duration = Duration::from_millis(500);

const NEAR: u32 = 0;
const BOTH: u32 = 1;
pub(super) const FAR: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct Way {
    port: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Way {}

#[repr(C)]
#[derive(Clone, Copy)]
struct FarKey {
    machine: [u8; 4],
    port: [u8; 2],
    pad: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for FarKey {}

impl FarKey {
    fn of(flow: Flow, port: [u8; 2]) -> Self {
        Self {
            machine: flow.machine.ip().octets(),
            port,
            pad: [0; 2],
        }
    }
}

struct Ways {
    ways: HashMap<MapData, FlowKey, Way>,
    fars: HashMap<MapData, FarKey, FlowKey>,
}

impl Ways {
    fn all() -> Result<Self> {
        Ok(Self {
            ways: table(WAYS)?,
            fars: table(FARS)?,
        })
    }

    /// The way of each connection of a cut. Those that have none get one.
    fn of(&mut self, cut: u32) -> Result<Vec<(Flow, u16)>> {
        let mut free = PORTS;
        let mut all = vec![];
        for flow in flows(cut)? {
            let key = FlowKey::from(flow);
            if let Ok(way) = self.ways.get(&key, 0) {
                all.push((flow, u16::from_be_bytes(way.port)));
                continue;
            }
            let port = loop {
                let port = free.next().context("more connections than ways")?;
                let far = FarKey::of(flow, port.to_be_bytes());
                match self.fars.insert(&far, &key, BPF_NOEXIST) {
                    Err(_) if self.fars.get(&far, 0).is_ok() => {}
                    done => break done.map(|()| port)?,
                }
            };
            let way = Way {
                port: port.to_be_bytes(),
            };
            self.ways.insert(&key, &way, 0)?;
            all.push((flow, port));
        }
        Ok(all)
    }
}

/// Never back to an earlier one. Nobody new is let in until then.
fn change(cut: u32, how: u32, until: u64) -> Result<()> {
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    let mut value = cuts.get(&cut, 0)?;
    ensure!(value.owner == Owner::Copy as u32, "cut {cut} has no copy");
    if value.how <= how {
        (value.how, value.until) = (how, until);
        cuts.insert(&cut, &value, 0)?;
    }
    Ok(())
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).expect("some seconds")
}

/// From now on what a copy says by the far way is understood, and until it is
/// taken nobody new is let in, but for no longer than this. Gives the ways that
/// there are.
pub fn understand(cut: u32, within: Duration) -> Result<Vec<(Flow, u16)>> {
    let _turn = turn()?;
    let mut ways = Ways::all()?;
    ways.of(cut)?;
    change(cut, BOTH, now() + nanos(within))?;
    // The last one who was let in just before.
    thread::sleep(A_FRAME);
    ways.of(cut)
}

/// The ways of all connections of a cut, for whoever has the turn.
pub(super) fn all_of(cut: u32) -> Result<Vec<(Flow, u16)>> {
    Ways::all()?.of(cut)
}

/// From now on the copy is reached by the far way, and new ones as well. Not if
/// the time for it is over, or nearly: the copy may have somebody by then of whom
/// it has not been told. Gives whether it is done.
pub fn take(cut: u32) -> Result<bool> {
    let _turn = turn()?;
    let value = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?;
    if value.how == BOTH && now() + nanos(A_LOOK) > value.until {
        return Ok(false);
    }
    change(cut, FAR, 0)?;
    Ok(true)
}

pub fn show() -> Result<()> {
    let Ok(all) = Ways::all() else {
        return Ok(());
    };
    for (far, flow) in all.fars.iter().filter_map(Result::ok) {
        let (address, port) = (Ipv4Addr::from(far.machine), u16::from_be_bytes(far.port));
        say!(
            "{address}:{port} stands for the client of {}",
            Flow::from(flow)
        );
    }
    Ok(())
}

/// Whether new ones come by the far way already: then the copy knows all of them,
/// and some that it must not forget.
pub fn are_taken(cut: u32) -> Result<bool> {
    Ok(table::<u32, CutValue>(CUTS)?.get(&cut, 0)?.how == FAR)
}

/// Whether the copy may be on another worker.
pub fn are_far(cut: u32) -> Result<bool> {
    Ok(table::<u32, CutValue>(CUTS)?.get(&cut, 0)?.how != NEAR)
}

/// These connections are over, and nothing stands for them any more. Not so if somebody has begun
/// another one with the same two ends by now: he has the way that was there.
pub fn leave<'a>(over: impl IntoIterator<Item = &'a Flow>) {
    let (Ok(mut all), Ok(has)) = (Ways::all(), table::<FlowKey, Has>(FLOWS)) else {
        return; // the valve is of a version that knew none
    };
    for flow in over {
        let key = FlowKey::from(*flow);
        if has.get(&key, 0).is_ok() {
            continue;
        }
        if let Ok(way) = all.ways.get(&key, 0) {
            let _ = all.fars.remove(&FarKey::of(*flow, way.port));
            let _ = all.ways.remove(&key);
        }
    }
}

/// Removes the ways of connections that are gone. The valve makes a way before
/// it lets somebody in by it: so whoever has none now is looked at twice.
pub fn sweep() -> Result<()> {
    let has = table::<FlowKey, Has>(FLOWS)?;
    let Ok(all) = Ways::all() else {
        return Ok(());
    };
    let is_lost = |key: &FlowKey| has.get(key, 0).is_err();
    let lost = all.fars.iter().filter_map(Result::ok);
    let lost: Vec<FlowKey> = lost.map(|(_, key)| key).filter(is_lost).collect();
    if !lost.is_empty() {
        thread::sleep(A_FRAME);
        let lost = lost.into_iter().filter(is_lost).map(Flow::from);
        leave(&lost.collect::<Vec<_>>());
    }
    Ok(())
}
