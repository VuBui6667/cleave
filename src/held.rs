//! The time in which nobody speaks: connections are held, a copy of their
//! machine comes to be behind a fence, and then they are given to it, or go
//! home.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

use crate::clients::Hops;
use crate::cut::{Clock, step};
use crate::valve::{self, Flow};
use crate::vx::{self, Machine};

/// A copy that nobody hears.
pub struct Fenced {
    pub copy: Machine,
    /// Its tap, and the number of that, if it is on this worker.
    here: Option<(String, u32)>,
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
    pub hops: Hops,
}

impl Held {
    pub fn begin(
        cut: u32,
        tap: &str,
        address: Ipv4Addr,
        flows: &[Flow],
        hops: Hops,
        is: u32,
        patience: Duration,
    ) -> Result<Self> {
        let silent = vx::knows_silent();
        let within = patience + BY_THE_KERNEL;
        valve::hold(cut, tap, address, flows, &hops, is, Some(within))?;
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
            hops,
        })
    }

    pub fn left(&self) -> Duration {
        self.patience.saturating_sub(self.since.elapsed())
    }

    /// The same for a copy that may not come, if another one is to be made then.
    pub fn left_for_this(&self) -> Duration {
        self.left().saturating_sub(self.patience * 3 / 10)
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
    ) -> Result<Fenced> {
        for _ in 0..3 {
            let copy = machine.copy(&machine.worker, point, name, self.silent)?;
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
                    here: Some((tap, fence.index)),
                    copy,
                    opens,
                });
            }
            clock.say("the fence was late: another copy");
            let _ = vx::run(&["machine", "stop", &copy.id]);
        }
        bail!("the fence was late three times")
    }

    /// The same on another worker, where no fence can be. It has one of its own from its first
    /// moment (`hush` in `bpf/far.bpf.c`), which it keeps until it has everybody.
    pub fn copy_there(
        &self,
        machine: &Machine,
        worker: &str,
        point: &str,
        name: &str,
    ) -> Result<Fenced> {
        ensure!(!self.left().is_zero(), "there is no time for it");
        let copy = machine.copy(worker, point, name, self.silent)?;
        step("created");
        let opens = copy.is_silent().then(|| {
            let (id, none) = (copy.id.clone(), copy.none());
            thread::spawn(move || vx::let_out(&id, &none))
        });
        Ok(Fenced {
            here: None,
            copy,
            opens,
        })
    }

    /// The decision, unless it comes too late: gives the copy's id.
    pub fn give(&self, fenced: Fenced) -> Result<String> {
        let Fenced { copy, here, opens } = fenced;
        if let Some(opens) = opens {
            let opened = opens.join().expect("no panic");
            opened.context("letting the copy speak behind the fence")?;
        }
        let mut over = self.over.lock().expect("no panic");
        ensure!(!*over, "it is too late");
        match here {
            Some((tap, index)) => valve::give(self.cut, &tap, Some(index), copy.address)?,
            None => valve::give_there(self.cut, copy.address)?,
        }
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
