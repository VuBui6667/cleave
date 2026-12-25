//! `cleave lift`: a session leaves with a copy of its machine.
//!
//! The decision is one write into the valve. Whoever comes after a crash reads
//! it there: before it, everything is undone and the original goes on; after
//! it, the rest is done.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::cut::{Clock, Cut, Work, step};
use crate::valve::{self, Flow, Owner};
use crate::vx::{self, Machine};

const SHORT: Duration = Duration::from_millis(5);
const LONG: Duration = Duration::from_secs(60);
const LOCKS: &str = "it still holds its locks there";
const CHANGED: &str = "the session has changed meanwhile";

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    machine: String,
    /// The session's application_name, such as pg_dump
    #[arg(long, required_unless_present = "pid")]
    app: Option<String>,
    /// The session's backend, when several have the same name
    #[arg(long)]
    pid: Option<u32>,
    /// Who asks PostgreSQL inside the machine
    #[arg(long, default_value = "postgres")]
    user: String,
    /// Give up, and leave everything as it was, when the connection has been
    /// held for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    patience: u64,
    /// Come back once the session has left; its copy is still removed when the
    /// client hangs up
    #[arg(long)]
    detach: bool,
}

/// The session that leaves, which is also what one who comes after a crash has
/// to know.
#[derive(Serialize, Deserialize)]
pub struct Away {
    /// Who asks PostgreSQL.
    user: String,
    pid: u32,
    flow: Flow,
    /// The server's data directory.
    data: String,
    /// Its virtual transaction.
    transaction: String,
    /// Where this program is, inside the machine and its copy.
    place: String,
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

/// What PostgreSQL knows of a session, unless that is against its leaving.
fn find(machine: &str, address: Ipv4Addr, user: &str, which: &str) -> Result<Away> {
    let found = sql(
        machine,
        user,
        &format!(
            "select s.pid, coalesce(host(s.client_addr), 'a local socket'), \
             coalesce(s.client_port, -1), current_setting('port'), \
             s.xact_start is not null, s.backend_xid is null, \
             (select count(*) from pg_locks l where l.pid = s.pid and l.mode <> 'AccessShareLock' \
              and not (l.locktype = 'virtualxid' and l.mode = 'ExclusiveLock')), \
             (select l.virtualtransaction from pg_locks l where l.pid = s.pid \
              and l.virtualxid = l.virtualtransaction), \
             current_setting('data_directory') \
             from pg_stat_activity s where s.backend_type = 'client backend' \
             and s.pid <> pg_backend_pid() and {which}"
        ),
    )?;
    let rows: Vec<&str> = found.lines().collect();
    ensure!(!rows.is_empty(), "no such session");
    ensure!(
        rows.len() == 1,
        "{} such sessions; say which with --pid: {}",
        rows.len(),
        rows.iter()
            .filter_map(|row| row.split('|').next())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let row: Vec<&str> = rows[0].splitn(9, '|').collect();
    let [
        pid,
        peer,
        peer_port,
        port,
        begun,
        no_id,
        locks,
        transaction,
        data,
    ] = row[..]
    else {
        bail!("PostgreSQL answered {found:?}");
    };
    let peer: Ipv4Addr = peer
        .parse()
        .with_context(|| format!("the session comes from {peer}, not over IPv4"))?;
    ensure!(
        !peer.is_loopback(),
        "the session comes from inside the machine"
    );
    ensure!(begun == "t", "the session is in no transaction");
    ensure!(
        no_id == "t",
        "the session has written: it has a transaction id"
    );
    ensure!(
        locks == "0",
        "the session holds locks above ACCESS SHARE, {locks} of them"
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(Away {
        user: user.to_owned(),
        pid: pid.parse()?,
        flow: Flow {
            machine: SocketAddrV4::new(address, port.parse()?),
            peer: SocketAddrV4::new(peer, peer_port.parse()?),
        },
        data: data.to_owned(),
        transaction: transaction.to_owned(),
        // Of its own: another lift of the same session may come later.
        place: format!("/var/lib/cleave/session-{pid}-{}", now.as_millis()),
    })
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
    let which = match (order.pid, &order.app) {
        (Some(pid), _) => format!("s.pid = {pid}"),
        (None, Some(app)) => format!("s.application_name = '{}'", app.replace('\'', "''")),
        (None, None) => bail!("which session?"),
    };
    let away = find(&machine.id, machine.address, &order.user, &which)?;
    let (cut, _own) = Cut::begin(&machine.id, Work::Lift(away))?;
    let Work::Lift(away) = &cut.work else {
        unreachable!("it was just written")
    };
    step("journal");
    if let Err(error) = cross(order, &clock, &cut, &machine, away) {
        return Err(match settle(&cut, away) {
            Ok(()) => error.context("nothing has changed: the session stays where it was"),
            Err(open) => error.context(cut.stays_open(&open)),
        });
    }
    let done = if order.detach {
        after(&cut, away, Some(&clock)).map(drop)
    } else {
        finish(&cut, away, Some(&clock))
    };
    done.map_err(|open| anyhow!("the session has left; {}", cut.stays_open(&open)))
}

/// A connection on which nobody speaks, for no longer than the patience lasts:
/// whatever Virtax does meanwhile, it goes home in time.
struct Held {
    cut: u32,
    since: Instant,
    patience: Duration,
    /// Whether it is over, one way or the other.
    over: Arc<Mutex<bool>>,
}

impl Held {
    fn begin(cut: u32, tap: &str, flow: Flow, patience: Duration) -> Result<Self> {
        valve::hold(cut, tap, &[flow])?;
        let since = Instant::now();
        let over = Arc::new(Mutex::new(false));
        let still = Arc::clone(&over);
        thread::spawn(move || {
            thread::sleep(patience);
            let mut over = still.lock().expect("no panic");
            if !*over {
                *over = true;
                if let Err(error) = valve::home(cut) {
                    eprintln!("sending the connection home: {error:#}");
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
    let pid = away.pid.to_string();
    let look = ["look", &pid, &away.data, &away.transaction];
    let flow = errand(id, &away.place, LONG, &look)??;
    ensure!(
        flow.parse::<Flow>()? == away.flow,
        "PostgreSQL and the kernel do not agree on the session's connection: {} and {flow}",
        away.flow
    );
    clock.say(format_args!(
        "backend {pid}, {flow}: read only, and may leave"
    ));
    valve::sweep();
    valve::guard_original(tap)?;
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connection with it.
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
    let held = Held::begin(cut.number, tap, away.flow, patience)?;
    clock.say("held: nobody speaks on the connection");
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

/// What is done while the connection is held: gives the copy's id.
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
        // The session has heard nothing since before the capture. What it has
        // not done in its transaction by now, it had not done then either.
        let now = scope.spawn(|| {
            let which = format!("s.pid = {}", away.pid);
            let now = find(id, machine.address, &away.user, &which)?;
            ensure!(
                now.transaction == away.transaction,
                "it is in another transaction"
            );
            Ok(())
        });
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

        // In the copy: it has its address, the session is there and may still
        // leave, and ends with its transaction.
        let receive = [
            "receive",
            &away.pid.to_string(),
            &away.data,
            &away.transaction,
            &away.flow.to_string(),
            &copy.address.to_string(),
            &(held.left().as_secs() + 1).to_string(),
        ];
        vx::until(held.left(), SHORT, || {
            errand(&copy.id, &away.place, held.left(), &receive)
        })
        .context("the copy does not answer")??;
        now.join().expect("no panic").context(CHANGED)?;
        step("checked");
        held.give(&tap, fenced, copy.address)?;
        Ok(copy.id)
    })
}

/// The original's run of the session ends: whether it has.
fn end(cut: &Cut, away: &Away) -> Result<bool> {
    let ended = sql(
        &cut.machine,
        &away.user,
        &format!(
            "select coalesce(bool_and(pg_terminate_backend(pid, 5000)), true) from pg_stat_activity \
             where pid = {} and client_port = {} and host(client_addr) = '{}'",
            away.pid,
            away.flow.peer.port(),
            away.flow.peer.ip()
        ),
    );
    match ended {
        Ok(ended) => Ok(ended == "t"),
        Err(_) if !vx::runs(&cut.machine)? => Ok(true),
        Err(error) => Err(error),
    }
}

/// The original's run of the session ends, and so do the copy's other
/// sessions. May be done twice. Gives whether the first is done.
fn after(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<bool> {
    let ended = end(cut, away);
    match (&ended, clock) {
        (Ok(true), Some(clock)) => clock.say("ended at the original: its locks are free"),
        (Ok(true), None) => {}
        (Ok(false), _) => eprintln!("the original's run of the session does not end yet: {LOCKS}"),
        (Err(error), _) => {
            eprintln!("ending the original's run of the session: {error:#}: {LOCKS}");
        }
    }
    step("ended");
    for copy in vx::called("machine", &cut.name)? {
        let _ = sql(
            &copy,
            &away.user,
            &format!(
                "select count(pg_terminate_backend(pid)) from pg_stat_activity \
                 where backend_type = 'client backend' and pid not in (pg_backend_pid(), {})",
                away.pid
            ),
        );
    }
    Ok(ended.unwrap_or(false))
}

/// After the decision: until the client has hung up and nothing is left.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    let mut ended = after(cut, away, clock)?;
    for copy in vx::called("machine", &cut.name)? {
        // Gone is gone only when the copy itself says so, or no longer runs.
        loop {
            let has = ["has", &away.flow.to_string()];
            match errand(&copy, &away.place, LONG, &has).flatten() {
                Ok(has) if has == "true" => {}
                Ok(_) => break,
                Err(_) if !vx::runs(&copy)? => break,
                Err(_) => {}
            }
            if !ended && end(cut, away).unwrap_or(false) {
                ended = true;
                eprintln!("it has ended at the original now");
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
    if let Some(clock) = clock {
        clock.say("the client has hung up");
    }
    ensure!(ended || end(cut, away)?, "{LOCKS}");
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
    let (machine, place, address) = (&cut.machine, &away.place, away.flow.machine.ip());
    if !vx::runs(machine)? {
        eprintln!("{machine} does not run: {place} is left in it");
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
