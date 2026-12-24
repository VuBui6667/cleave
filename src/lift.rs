//! `cleave lift`: a session leaves with a copy of its machine.
//!
//! The decision is one write into the valve. Whoever comes after a crash reads
//! it there: before it, everything is undone and the original goes on; after
//! it, the rest is done.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::cut::{self, Clock, Cut, Work, step};
use crate::valve::{self, Flow, Owner};
use crate::vx::{self, Machine};

const SHORT: Duration = Duration::from_millis(5);
const LONG: Duration = Duration::from_secs(60);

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

/// What one who comes after a crash has to know of a lift.
#[derive(Serialize, Deserialize)]
pub struct Away {
    user: String,
    pid: u32,
    flow: String,
}

struct Session {
    pid: u32,
    flow: Flow,
    /// The data directory.
    data: String,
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

/// Where this program is, inside the machine and its copy.
fn place(pid: u32) -> String {
    format!("/var/lib/cleave/session-{pid}")
}

/// Sends the program on an errand inside a machine.
fn errand(machine: &str, pid: u32, patience: Duration, words: &[&str]) -> Result<String> {
    let program = format!("{}/cleave", place(pid));
    let patience = format!("{}s", patience.as_secs() + 1);
    let mut all = vec!["machine", "exec", "--no-terminal", "--timeout", &patience];
    all.extend([machine, "--", &program, "backend"]);
    all.extend(words);
    vx::run(&all)
}

fn find(order: &Order, machine: &str, address: Ipv4Addr) -> Result<Session> {
    let which = match (order.pid, &order.app) {
        (Some(pid), _) => format!("s.pid = {pid}"),
        (None, Some(app)) => format!("s.application_name = '{}'", app.replace('\'', "''")),
        (None, None) => bail!("which session?"),
    };
    let found = sql(
        machine,
        &order.user,
        &format!(
            "select s.pid, coalesce(host(s.client_addr), 'a local socket'), coalesce(s.client_port, -1), \
             s.xact_start is not null, s.backend_xid is null, \
             (select count(*) from pg_locks l where l.pid = s.pid and l.mode <> 'AccessShareLock' \
              and not (l.locktype = 'virtualxid' and l.mode = 'ExclusiveLock')), \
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
    let row: Vec<&str> = rows[0].split('|').collect();
    let [pid, peer, port, transaction, no_id, locks, data] = row[..] else {
        bail!("PostgreSQL answered {found:?}");
    };
    let peer: Ipv4Addr = peer
        .parse()
        .with_context(|| format!("the session comes from {peer}, not over IPv4"))?;
    ensure!(
        !peer.is_loopback(),
        "the session comes from inside the machine"
    );
    ensure!(transaction == "t", "the session is in no transaction");
    ensure!(
        no_id == "t",
        "the session has written: it has a transaction id"
    );
    ensure!(
        locks == "0",
        "the session has {locks} locks above ACCESS SHARE"
    );
    Ok(Session {
        pid: pid.parse()?,
        flow: Flow {
            machine: SocketAddrV4::new(address, 5432),
            peer: SocketAddrV4::new(peer, port.parse()?),
        },
        data: data.to_owned(),
    })
}

/// Brings the program into the machine, and has it look at the session: which
/// connection it has, and whether it may only read.
fn look(machine: &str, session: &mut Session) -> Result<()> {
    let pid = session.pid.to_string();
    vx::bring(machine, &place(session.pid), "")?;
    let flow: Flow = errand(machine, session.pid, LONG, &["look", &pid])?.parse()?;
    ensure!(
        flow.peer == session.flow.peer && flow.machine.ip() == session.flow.machine.ip(),
        "PostgreSQL and the kernel do not agree on the session's connection: {} and {flow}",
        session.flow
    );
    session.flow = flow;
    Ok(())
}

/// Takes the program out of the machine again.
fn leave(machine: &str, pid: u32) -> Result<()> {
    vx::inside(machine, &format!("rm -rf '{}'", place(pid)))?;
    Ok(())
}

pub fn lift(order: &Order) -> Result<()> {
    let clock = Clock::start();
    // SAFETY: geteuid has no conditions.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "lift works on the worker's network, and has to run as root"
    );
    let machine = Machine::running(&order.machine)?;
    let id = &*machine.id;
    ensure!(
        valve::is_here(&valve::tap_name("virtax-x", id, &machine.net)),
        "the machine runs on {}, and lift has to run there",
        machine.worker
    );
    let mut session = find(order, id, machine.address)?;
    if let Err(error) = look(id, &mut session) {
        leave(id, session.pid)?;
        return Err(error);
    }
    clock.say(format_args!(
        "backend {}, {}: read only, and may leave",
        session.pid, session.flow
    ));

    let away = Away {
        user: order.user.clone(),
        pid: session.pid,
        flow: session.flow.to_string(),
    };
    let (cut, own) = Cut::begin(id, Work::Lift(away))?;
    let Work::Lift(away) = &cut.work else {
        unreachable!("it was just written")
    };
    step("journal");
    if let Err(error) = cross(order, &clock, &cut, &machine, &session) {
        drop(own); // the one who comes after undoes it
        cut::settle(Some(cut.number))?;
        return Err(error.context("nothing has changed: the session stays where it was"));
    }
    if order.detach {
        return after(&cut, away, Some(&clock));
    }
    finish(&cut, away, Some(&clock))
}

/// Up to the decision, and the decision.
fn cross(
    order: &Order,
    clock: &Clock,
    cut: &Cut,
    machine: &Machine,
    session: &Session,
) -> Result<()> {
    let (id, name) = (&*cut.machine, &*cut.name);
    let tap = &valve::tap_name("virtax-x", id, &machine.net);
    let address = session.flow.machine.ip();
    valve::sweep();
    valve::guard_original(tap)?;
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connection with it.
    let keep = ["keep", &address.to_string()];
    errand(id, session.pid, LONG, &keep).context("giving the machine its address a second time")?;
    let nowhere = vx::make(&["network", "create", "--name", name])?;
    // One capture while everything runs, so that the next has little to save.
    let first = vx::make(&["machine", "capture", id, "--name", name])?;
    vx::run(&["point", "wait", &first])?;
    clock.say("ready to hold");
    step("ready");

    valve::hold(cut.number, tap, &[session.flow])?;
    let held = Instant::now();
    let patience = Duration::from_secs(order.patience);
    clock.say("held: nobody speaks on the connection");
    step("held");
    let point = vx::make(&["machine", "capture", id, "--name", name])?;
    vx::run(&["point", "wait", &point])?;
    step("captured");
    let mut made = None;
    for _ in 0..3 {
        let copy = machine.copy(&point, name, &nowhere)?;
        step("created");
        let copy_tap = valve::tap_name("virtax-x", &copy.id, &copy.net);
        let fence = valve::fence(&copy_tap, patience.saturating_sub(held.elapsed()))?;
        if fence.before == 0 {
            made = Some((copy, copy_tap, fence.index));
            break;
        }
        clock.say("the fence was late: another copy");
        let _ = vx::run(&["machine", "stop", &copy.id]);
    }
    let (copy, copy_tap, fenced) = made.context("the fence was late three times")?;
    let (copy, new) = (copy.id, copy.address);
    step("fenced");

    // In the copy: it has its address, the session is there and still read only,
    // and from its next statement on it can neither write by default nor have a
    // write confirmed.
    let pid = session.pid.to_string();
    let seconds = order.patience.to_string();
    let receive = ["receive", &pid, &new.to_string(), &session.data, &seconds];
    vx::until(patience.saturating_sub(held.elapsed()), SHORT, || {
        // What the machine says of the session is an answer; that it does not
        // take the order yet is none.
        let answer = errand(&copy, session.pid, patience, &receive);
        match answer {
            Err(error) if error.to_string().contains("Error: ") => Ok(Err(error)),
            answer => answer.map(Ok),
        }
    })
    .context("the copy does not answer")??;
    step("checked");
    ensure!(
        held.elapsed() < patience,
        "the connection was held for too long"
    );
    valve::give(cut.number, &copy_tap, Some(fenced), new)?;
    clock.say(format_args!(
        "given to the copy {copy}, held for {} ms",
        held.elapsed().as_millis()
    ));
    step("given");
    Ok(())
}

/// The original's run of the session ends, and so do the copy's other
/// sessions. May be done twice.
fn after(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    let flow: Flow = away.flow.parse()?;
    let (pid, user) = (away.pid, &away.user);
    let original = sql(
        &cut.machine,
        user,
        &format!(
            "select count(pg_terminate_backend(pid, 5000)) from pg_stat_activity where pid = {pid} \
             and client_port = {} and host(client_addr) = '{}'",
            flow.peer.port(),
            flow.peer.ip()
        ),
    );
    match (&original, clock) {
        (Ok(_), Some(clock)) => clock.say("ended at the original: its locks are free"),
        (Err(error), _) => eprintln!("the original did not end its run of the session: {error:#}"),
        _ => {}
    }
    step("ended");
    for copy in vx::called("machine", &cut.name)? {
        let _ = sql(
            &copy,
            user,
            &format!(
                "select count(pg_terminate_backend(pid)) from pg_stat_activity \
                 where backend_type = 'client backend' and pid not in (pg_backend_pid(), {pid})"
            ),
        );
    }
    Ok(())
}

/// After the decision: until the client has hung up and nothing is left.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    after(cut, away, clock)?;
    for copy in vx::called("machine", &cut.name)? {
        // Gone is gone only when the copy itself says so, or no longer runs.
        loop {
            match errand(&copy, away.pid, LONG, &["has", &away.flow]).as_deref() {
                Ok("true") => {}
                Ok(_) => break,
                Err(_) if vx::json(&["machine", "get", &copy])?["phase"] != "running" => break,
                Err(_) => {}
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
    if let Some(clock) = clock {
        clock.say("the client has hung up");
    }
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
    if let Err(error) = leave(&cut.machine, away.pid) {
        eprintln!("the program is left in the machine: {error:#}");
    }
    cut.end()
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
