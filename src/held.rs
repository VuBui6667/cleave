//! The time in which nobody speaks: connections are held, a copy of their
//! machine comes to be behind a fence, and then they are given to it, or go
//! home.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

use crate::cut::{Clock, step};
use crate::valve::{self, Flow};
use crate::vx::{self, Machine};

/// A copy that nobody hears, its tap and the number of that.
pub struct Fenced {
    pub copy: Machine,
    pub tap: String,
    pub index: u32,
}

/// Connections on which nobody speaks, for no longer than the patience lasts:
/// whatever Virtax does meanwhile, they go home in time.
pub struct Held {
    cut: u32,
    pub since: Instant,
    patience: Duration,
    /// Whether it is over, one way or the other.
    over: Arc<Mutex<bool>>,
}

impl Held {
    pub fn begin(cut: u32, tap: &str, flows: &[Flow], patience: Duration) -> Result<Self> {
        valve::hold(cut, tap, flows)?;
        let since = Instant::now();
        let over = Arc::new(Mutex::new(false));
        let still = Arc::clone(&over);
        thread::spawn(move || {
            thread::sleep(patience);
            let mut over = still.lock().expect("no panic");
            if !*over {
                *over = true;
                if let Err(error) = valve::home(cut) {
                    note!("sending the connections home: {error:#}");
                }
                vx::stop();
            }
        });
        Ok(Self {
            cut,
            since,
            patience,
            over,
        })
    }

    pub fn left(&self) -> Duration {
        self.patience.saturating_sub(self.since.elapsed())
    }

    /// A copy of the machine behind the fence, before which it has said nothing.
    pub fn copy(
        &self,
        clock: &Clock,
        machine: &Machine,
        point: &str,
        name: &str,
        network: &str,
    ) -> Result<Fenced> {
        for _ in 0..3 {
            let copy = machine.copy(point, name, network)?;
            step("created");
            let tap = valve::tap_name("virtax-x", &copy.id, &copy.net);
            let fence = valve::fence(&tap, self.left()).context("the copy did not come in time")?;
            if fence.before == 0 {
                step("fenced");
                let index = fence.index;
                return Ok(Fenced { copy, tap, index });
            }
            clock.say("the fence was late: another copy");
            let _ = vx::run(&["machine", "stop", &copy.id]);
        }
        bail!("the fence was late three times")
    }

    /// The decision, unless it comes too late.
    pub fn give(&self, tap: &str, fenced: u32, copy: Ipv4Addr) -> Result<()> {
        let mut over = self.over.lock().expect("no panic");
        ensure!(!*over, "it is too late");
        valve::give(self.cut, tap, Some(fenced), copy)?;
        *over = true;
        Ok(())
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        *self.over.lock().expect("no panic") = true;
        vx::go_on();
    }
}
