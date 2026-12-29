//! The time in which nobody speaks: connections are held, a copy of their
//! machine comes to be behind a fence, and then they are given to it, or go
//! home.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

use crate::cut::{Clock, step};
use crate::valve::{self, Flow};
use crate::vx::{self, Machine};

/// A copy that nobody hears.
pub struct Fenced {
    pub copy: Machine,
    /// Its tap, and the number of that.
    tap: String,
    index: u32,
    /// What lets a copy that is silent speak, behind the fence.
    opens: Option<JoinHandle<Result<()>>>,
}

/// How much longer than this program the kernel waits. It ends the hold when this
/// program does not: if it was killed together with the one who comes after, or
/// somebody has pressed Ctrl-Z.
const BY_THE_KERNEL: Duration = Duration::from_secs(1);

/// Connections on which nobody speaks, for no longer than the patience lasts:
/// whatever Virtax does meanwhile, they go home in time.
pub struct Held {
    cut: u32,
    pub since: Instant,
    patience: Duration,
    /// Whether it is over, one way or the other.
    over: Arc<Mutex<bool>>,
    /// Whether this Virtax can make a machine that says nothing to anybody.
    silent: bool,
}

impl Held {
    pub fn begin(
        cut: u32,
        tap: &str,
        address: Ipv4Addr,
        flows: &[Flow],
        is: u32,
        patience: Duration,
    ) -> Result<Self> {
        let silent = vx::knows_silent();
        let within = patience + BY_THE_KERNEL;
        valve::hold(cut, tap, address, flows, is, Some(within))?;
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
            silent,
        })
    }

    pub fn left(&self) -> Duration {
        self.patience.saturating_sub(self.since.elapsed())
    }

    /// A copy of the machine behind the fence, before which nobody has heard it:
    /// it has said nothing, or Virtax has let nothing through. That may let it
    /// speak once it is behind the fence.
    pub fn copy(
        &self,
        clock: &Clock,
        machine: &Machine,
        point: &str,
        name: &str,
        network: &str,
    ) -> Result<Fenced> {
        for _ in 0..3 {
            let copy = machine.copy(point, name, network, self.silent)?;
            step("created");
            let tap = valve::tap_name("virtax-x", &copy.id, &copy.net);
            let fence = valve::fence(&tap, self.left()).context("the copy did not come in time")?;
            if fence.before == 0 || copy.is_silent() {
                step("fenced");
                let opens = copy.is_silent().then(|| {
                    let (id, none) = (copy.id.clone(), copy.none());
                    thread::spawn(move || vx::let_out(&id, &none))
                });
                return Ok(Fenced {
                    index: fence.index,
                    copy,
                    tap,
                    opens,
                });
            }
            clock.say("the fence was late: another copy");
            let _ = vx::run(&["machine", "stop", &copy.id]);
        }
        bail!("the fence was late three times")
    }

    /// The decision, unless it comes too late: gives the copy's id.
    pub fn give(&self, fenced: Fenced) -> Result<String> {
        let Fenced {
            copy,
            tap,
            index,
            opens,
        } = fenced;
        if let Some(opens) = opens {
            let opened = opens.join().expect("no panic");
            opened.context("letting the copy speak behind the fence")?;
        }
        let mut over = self.over.lock().expect("no panic");
        ensure!(!*over, "it is too late");
        valve::give(self.cut, &tap, Some(index), copy.address)?;
        *over = true;
        Ok(copy.id)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        *self.over.lock().expect("no panic") = true;
        vx::go_on();
    }
}
