//! `cleave lift`: sessions leave with a copy of their machine.
//!
//! The decision is one write into the valve. Whoever comes after a crash reads
//! it there: before it, everything is undone and the original goes on; after
//! it, the rest is done.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::backend::{self, Session, Which};
use crate::cut::{Clock, Cut, Work, step};
use crate::valve::{self, Flow, Owner};
use crate::vx::{self, Machine};

const SHORT: Duration = Duration::from_millis(5);
const LONG: Duration = Duration::from_secs(60);

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    machine: String,
    /// The application_name, such as pg_dump. All sessions that have it leave
    /// together, as those of a `pg_dump -j` have to
    #[arg(long, required_unless_present = "pid")]
    app: Option<String>,
    /// Only the session of this backend, or of these: 98,99
    #[arg(long, value_delimiter = ',')]
    pid: Vec<u32>,
    /// Who asks PostgreSQL inside the machine
    #[arg(long, default_value = "postgres")]
    user: String,
    /// Give up, and leave everything as it was, when the connections have been
    /// held for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    patience: u64,
    /// Come back once the sessions have left; their copy is still removed when
    /// the last client hangs up
    #[arg(long)]
    detach: bool,
}

/// The sessions that leave, which is also what one who comes after a crash has
/// to know.
#[derive(Serialize, Deserialize)]
pub struct Away {
    /// Who asks PostgreSQL.
    user: String,
    /// The server's data directory.
    data: String,
    sessions: Vec<Session>,
    /// The machine's address.
    address: Ipv4Addr,
    /// Where this program is, inside the machine and its copy.
    place: String,
}

impl Away {
    /// What to say, of one or of several.
    fn say<'a>(&self, one: &'a str, several: &'a str) -> &'a str {
        match self.sessions.len() {
            1 => one,
            _ => several,
        }
    }

    fn locks(&self) -> &'static str {
        self.say(
            "it still holds its locks there",
            "they still hold their locks there",
        )
    }

    fn flows(&self) -> Vec<Flow> {
        self.sessions.iter().map(|one| one.flow).collect()
    }

    /// Has the program do something about all of them inside a machine.
    fn errand(
        &self,
        machine: &str,
        patience: Duration,
        what: &str,
        more: &[&str],
    ) -> Result<Result<String>> {
        let sessions: Vec<String> = self.sessions.iter().map(Session::to_string).collect();
        let sessions: Vec<&str> = sessions.iter().map(String::as_str).collect();
        let of = ["--user", &self.user, "--data", &self.data];
        let words = [&[what], &of[..], more, &sessions].concat();
        errand(machine, &self.place, patience, &words)
    }
}

fn sql(machine: &str, user: &str, statement: &str) -> Result<String> {
    vx::run(&[
        "machine",
        "exec",
        "--no-terminal",
        machine,
        "--",
        "psql",
        "-U",
        user,
        "-d",
        "postgres",
        "-XAtqc",
        statement,
    ])
}

/// Sends the program on an errand inside a machine: whether it got there, and
/// what it says.
fn errand(
    machine: &str,
    place: &str,
    patience: Duration,
    words: &[&str],
) -> Result<Result<String>> {
    let words = [&["backend"], words].concat();
    vx::ask(machine, place, patience, &words)
}

pub fn lift(order: &Order) -> Result<()> {
    let clock = Clock::start();
    // SAFETY: geteuid has no conditions.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "lift works on the worker's network, and has to run as root"
    );
    let machine = Machine::running(&order.machine)?;
    ensure!(
        valve::is_here(&valve::tap_name("virtax-x", &machine.id, &machine.net)),
        "the machine runs on {}, and lift has to run there",
        machine.worker
    );
    let which = match (&order.pid[..], &order.app) {
        ([], Some(app)) => Which::Named(app),
        ([], None) => bail!("which session?"),
        (pids, _) => Which::Backends(pids),
    };
    let found = sql(&machine.id, &order.user, &which.question())?;
    let (data, sessions) = which.answer(&found, machine.address)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let away = Away {
        user: order.user.clone(),
        data,
        // Of its own: another lift of the same session may come later.
        place: format!(
            "/var/lib/cleave/session-{}-{}",
            sessions[0].pid,
            now.as_millis()
        ),
        sessions,
        address: machine.address,
    };
    let (cut, _own) = Cut::begin(&machine.id, Work::Lift(away))?;
    let Work::Lift(away) = &cut.work else {
        unreachable!("it was just written")
    };
    step("journal");
    if let Err(error) = cross(order, &clock, &cut, &machine, away) {
        return Err(match settle(&cut, away) {
            Ok(()) => error.context(away.say(
                "nothing has changed: the session stays where it was",
                "nothing has changed: the sessions stay where they were",
            )),
            Err(open) => error.context(cut.stays_open(&open)),
        });
    }
    let done = if order.detach {
        after(&cut, away, Some(&clock));
        Ok(())
    } else {
        finish(&cut, away, Some(&clock))
    };
    let who = away.say("the session has", "the sessions have");
    done.map_err(|open| anyhow!("{who} left; {}", cut.stays_open(&open)))
}

/// Connections on which nobody speaks, for no longer than the patience lasts:
/// whatever Virtax does meanwhile, they go home in time.
struct Held {
    cut: u32,
    since: Instant,
    patience: Duration,
    /// Whether it is over, one way or the other.
    over: Arc<Mutex<bool>>,
}

impl Held {
    fn begin(cut: u32, tap: &str, flows: &[Flow], patience: Duration) -> Result<Self> {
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

    fn left(&self) -> Duration {
        self.patience.saturating_sub(self.since.elapsed())
    }

    /// The decision, unless it comes too late.
    fn give(&self, tap: &str, fenced: u32, copy: Ipv4Addr) -> Result<()> {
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

/// Up to the decision, and the decision.
fn cross(order: &Order, clock: &Clock, cut: &Cut, machine: &Machine, away: &Away) -> Result<()> {
    let (id, name) = (&*cut.machine, &*cut.name);
    let tap = &valve::tap_name("virtax-x", id, &machine.net);
    vx::bring(id, &away.place, "")?;
    away.errand(id, LONG, "look", &[])??;
    let pids: Vec<String> = away
        .sessions
        .iter()
        .map(|one| one.pid.to_string())
        .collect();
    clock.say(match &away.sessions[..] {
        [one] => format!(
            "backend {}, {}: read only, and may leave",
            one.pid, one.flow
        ),
        _ => format!(
            "backends {}: read only, and may leave together",
            pids.join(", ")
        ),
    });
    valve::sweep();
    valve::guard_original(tap)?;
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connections with it.
    let keep = ["keep", &machine.address.to_string(), &away.place];
    errand(id, &away.place, LONG, &keep)
        .flatten()
        .context("giving the machine its address a second time")?;
    let nowhere = vx::make(&["network", "create", "--name", name])?;
    // One capture while everything runs, so that the next has little to save.
    let first = vx::make(&["machine", "capture", id, "--name", name])?;
    vx::run(&["point", "wait", &first])?;
    clock.say("ready to hold");
    step("ready");

    let patience = Duration::from_secs(order.patience);
    let held = Held::begin(cut.number, tap, &away.flows(), patience)?;
    clock.say(match away.sessions.len() {
        1 => "held: nobody speaks on the connection".to_owned(),
        all => format!("held: nobody speaks on their {all} connections"),
    });
    step("held");
    let copy = hand_over(clock, cut, machine, away, &nowhere, &held).map_err(|error| {
        if held.left().is_zero() {
            anyhow!("the copy was not ready within {} s", order.patience)
        } else {
            error
        }
    })?;
    clock.say(format_args!(
        "given to the copy {copy}, held for {} ms",
        held.since.elapsed().as_millis()
    ));
    step("given");
    Ok(())
}

/// What is done while the connections are held: gives the copy's id.
fn hand_over(
    clock: &Clock,
    cut: &Cut,
    machine: &Machine,
    away: &Away,
    nowhere: &str,
    held: &Held,
) -> Result<String> {
    let (id, name) = (&*cut.machine, &*cut.name);
    let point = vx::make(&["machine", "capture", id, "--name", name])?;
    vx::run(&["point", "wait", &point])?;
    step("captured");
    thread::scope(|scope| {
        // They have heard nothing since before the capture. What the original
        // says of them now was so then.
        let now = scope.spawn(|| away.errand(id, held.left(), "still", &[]).flatten());
        let mut made = None;
        for _ in 0..3 {
            let copy = machine.copy(&point, name, nowhere)?;
            step("created");
            let tap = valve::tap_name("virtax-x", &copy.id, &copy.net);
            let fence = valve::fence(&tap, held.left()).context("the copy did not come in time")?;
            if fence.before == 0 {
                made = Some((copy, tap, fence.index));
                break;
            }
            clock.say("the fence was late: another copy");
            let _ = vx::run(&["machine", "stop", &copy.id]);
        }
        let (copy, tap, fenced) = made.context("the fence was late three times")?;
        step("fenced");

        // In the copy: it has its address, the sessions are there and may still
        // leave, and end with their transactions.
        let address = copy.address.to_string();
        let left = (held.left().as_secs() + 1).to_string();
        let receive = ["--address", &address, "--patience", &left];
        vx::until(held.left(), SHORT, || {
            away.errand(&copy.id, held.left(), "receive", &receive)
        })
        .context("the copy does not answer")??;
        now.join().expect("no panic").context(away.say(
            "the session has changed meanwhile",
            "the sessions have changed meanwhile",
        ))?;
        step("checked");
        held.give(&tap, fenced, copy.address)?;
        Ok(copy.id)
    })
}

/// The original's run of the sessions ends: whether it has.
fn end(cut: &Cut, away: &Away) -> Result<bool> {
    match away.errand(&cut.machine, LONG, "end", &[]).flatten() {
        Ok(ended) => {
            let mut words = ended.split_whitespace();
            let ended = words.next() == Some("true");
            for late in words {
                note!(
                    "backend {late} had just begun to read at the same moment as one that has \
                     left, without whose locks it might read what is not so: it has ended too"
                );
            }
            Ok(ended)
        }
        Err(_) if !vx::runs(&cut.machine)? => Ok(true),
        Err(error) => Err(error),
    }
}

/// The same, and says how it went. May be done twice.
fn after(cut: &Cut, away: &Away, clock: Option<&Clock>) -> bool {
    let ended = end(cut, away);
    match (&ended, clock) {
        (Ok(true), Some(clock)) => clock.say(away.say(
            "ended at the original: its locks are free",
            "ended at the original: their locks are free",
        )),
        (Ok(true), None) => {}
        (Ok(false), _) => note!(
            "the original's run of {} does not end yet: {}",
            away.say("the session", "the sessions"),
            away.locks()
        ),
        (Err(error), _) => {
            note!(
                "ending the original's run of {}: {error:#}: {}",
                away.say("the session", "the sessions"),
                away.locks()
            );
        }
    }
    // In the copy nobody else has anything to do. If they do not hear it that
    // does not matter: nobody hears them either, and the copy will be gone.
    for copy in vx::called("machine", &cut.name).unwrap_or_default() {
        let _ = away.errand(&copy, LONG, "alone", &[]);
    }
    step("ended");
    ended.unwrap_or(false)
}

/// After the decision: until the clients have hung up and nothing is left.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    let mut ended = after(cut, away, clock);
    for copy in vx::called("machine", &cut.name)? {
        // Gone is gone only when the copy itself says so, or no longer runs.
        loop {
            let flows: Vec<String> = valve::flows(cut.number)?
                .iter()
                .map(Flow::to_string)
                .collect();
            if flows.is_empty() {
                break;
            }
            let flows: Vec<&str> = flows.iter().map(String::as_str).collect();
            let has = [&["has"], &flows[..]].concat();
            match errand(&copy, &away.place, LONG, &has).flatten() {
                Ok(has) if has == backend::NONE => break,
                Err(_) if !vx::runs(&copy)? => break,
                _ => {}
            }
            if !ended && end(cut, away).unwrap_or(false) {
                ended = true;
                note!(
                    "{} ended at the original now",
                    away.say("it has", "they have")
                );
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
    if let Some(clock) = clock {
        clock.say(away.say("the client has hung up", "all clients have hung up"));
    }
    ensure!(ended || end(cut, away)?, "{}", away.locks());
    // The original may still say goodbye. From here on it may: there is no
    // connection any more that it could disturb, and the answer ends it.
    clean(cut, away)?;
    if let Some(clock) = clock {
        clock.say("the copy is removed");
    }
    Ok(())
}

fn clean(cut: &Cut, away: &Away) -> Result<()> {
    cut.clean()?;
    if valve::owner(cut.number).is_some() {
        valve::forget(cut.number)?;
    }
    valve::sweep();
    leave(cut, away)?;
    cut.end()
}

/// Takes the address and the program out of the machine again.
fn leave(cut: &Cut, away: &Away) -> Result<()> {
    let (machine, place, address) = (&cut.machine, &away.place, away.address);
    if !vx::runs(machine)? {
        note!("{machine} does not run: {place} is left in it");
        return Ok(());
    }
    vx::inside(
        machine,
        &format!(
            "cd '{place}' || exit 0; \
             [ ! -x cleave ] || ./cleave backend release {address} '{place}' && rm -rf '{place}'"
        ),
    )
    .context("tidying up in the machine")?;
    Ok(())
}

/// Finishes or undoes what a killed lift left.
pub fn settle(cut: &Cut, away: &Away) -> Result<()> {
    match valve::owner(cut.number) {
        Some(Owner::Copy) => finish(cut, away, None),
        Some(Owner::Nobody) => {
            valve::home(cut.number)?;
            clean(cut, away)
        }
        Some(Owner::Original) | None => clean(cut, away),
    }
}
