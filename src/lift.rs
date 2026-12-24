//! `cleave lift`: a session leaves with a copy of its machine.
//!
//! The decision is one write into the valve. Whoever comes after a crash reads
//! it there: before it, everything is undone and the original goes on; after
//! it, the rest is done.

use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use object::{Object, ObjectSymbol};
use serde::{Deserialize, Serialize};

use crate::cut::{self, Clock, Cut, Work, step};
use crate::valve::{self, Flow, Owner};
use crate::vx::{self, Machine};

const SHORT: Duration = Duration::from_millis(5);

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
    #[arg(long, default_value_t = 10)]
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

/// Where PostgreSQL keeps what no view shows, in the backend's memory.
struct Memory {
    read_only: u64,
    default_read_only: u64,
    reload: u64,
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

/// One byte of a process's memory, as a shell reads it.
fn byte(pid: u32, at: u64) -> String {
    format!("$(dd if=/proc/{pid}/mem bs=1 skip={at} count=1 2>/dev/null | od -An -tu1 | tr -d ' ')")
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

/// The session's one TCP connection, from the machine's side; more than one
/// is refused, the copy could not go on with the others.
fn connection(machine: &str, session: &mut Session) -> Result<()> {
    let pid = session.pid;
    let table = vx::inside(
        machine,
        &format!(
            "for s in $(ls -l /proc/{pid}/fd | sed -n 's/.*socket:\\[\\([0-9]*\\)\\].*/\\1/p' | sort -u); do \
             awk -v s=$s '$10 == s && $4 != \"0A\" {{print $2, $3}}' /proc/net/tcp /proc/net/tcp6; done"
        ),
    )?;
    let lines: Vec<&str> = table.lines().collect();
    ensure!(
        lines.len() == 1,
        "the session has {} TCP connections, and only one can go with it",
        lines.len()
    );
    let (own, peer) = lines[0].split_once(' ').context("an odd /proc/net/tcp")?;
    let end = |text: &str| -> Result<SocketAddrV4> {
        let (address, port) = text.split_once(':').context("an odd address")?;
        ensure!(
            address.len() == 8,
            "the session's connection is not over IPv4"
        );
        Ok(SocketAddrV4::new(
            Ipv4Addr::from(u32::from_str_radix(address, 16)?.to_le_bytes()),
            u16::from_str_radix(port, 16)?,
        ))
    };
    let flow = Flow {
        machine: end(own)?,
        peer: end(peer)?,
    };
    ensure!(
        flow.peer == session.flow.peer && flow.machine.ip() == session.flow.machine.ip(),
        "PostgreSQL and the kernel do not agree on the session's connection: {} and {flow}",
        session.flow
    );
    session.flow = flow;
    Ok(())
}

fn memory(machine: &str, pid: u32) -> Result<Memory> {
    let binary = vx::bytes(&[
        "machine",
        "exec",
        "--no-terminal",
        machine,
        "--",
        "cat",
        &format!("/proc/{pid}/exe"),
    ])?;
    let file = object::File::parse(&*binary).context("reading PostgreSQL's program")?;
    let maps = vx::inside(
        machine,
        &format!("grep -m1 \" $(readlink /proc/{pid}/exe)\" /proc/{pid}/maps"),
    )?;
    let base = match file.kind() {
        object::ObjectKind::Dynamic => {
            u64::from_str_radix(maps.split('-').next().unwrap_or_default(), 16)?
        }
        _ => 0,
    };
    let at = |name: &str| {
        file.dynamic_symbols()
            .find(|symbol| symbol.name() == Ok(name) && symbol.is_definition())
            .map(|symbol| base + symbol.address())
            .with_context(|| format!("PostgreSQL's program does not name {name}"))
    };
    Ok(Memory {
        read_only: at("XactReadOnly")?,
        default_read_only: at("DefaultXactReadOnly")?,
        reload: at("ConfigReloadPending")?,
    })
}

pub fn lift(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let machine = Machine::running(&order.machine)?;
    let id = &*machine.id;
    let mut session = find(order, id, machine.address)?;
    connection(id, &mut session)?;
    let memory = memory(id, session.pid)?;
    ensure!(
        vx::inside(id, &format!("echo {}", byte(session.pid, memory.read_only)))? == "1",
        "the session's transaction is not READ ONLY"
    );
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
    if let Err(error) = cross(order, &clock, &cut, &machine, &session, &memory) {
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
    memory: &Memory,
) -> Result<()> {
    let (id, name) = (&*cut.machine, &*cut.name);
    let tap = &valve::tap_name("virtax-x", id, &machine.net);
    let address = session.flow.machine.ip();
    valve::sweep();
    valve::guard_original(tap)?;
    // The copy's init wipes the net's addresses for its new one. On the
    // loopback the old one stays, and the connection with it.
    vx::inside(
        id,
        &format!(
            "ip addr add {address}/32 dev lo 2>/dev/null; \
             echo 2 >/proc/sys/net/ipv4/conf/all/arp_announce && ip -4 addr show dev lo | grep -q {address}/"
        ),
    )
    .context("giving the machine its address a second time, on lo (this needs ip in the machine)")?;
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
        let copy = machine.copy(&point, name, &nowhere, &machine.worker)?;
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

    // In the copy: its net is set, the session is there and still read only,
    // and from its next transaction on it can neither write by default nor
    // have a write confirmed.
    let (pid, data) = (session.pid, &session.data);
    let mut script = String::new();
    write!(
        script,
        "until grep -q '{new}$' /proc/net/fib_trie; do sleep 0.01; done; \
         [ {read_only} = 1 ] || {{ echo 'the session is no longer read only'; exit 0; }}; \
         printf '%s\\n' \"default_transaction_read_only = on\" \"synchronous_standby_names = '*'\" \
         >>'{data}/postgresql.auto.conf'; \
         kill -HUP $(head -1 '{data}/postmaster.pid'); \
         until [ {default} = 1 ] || [ {reload} = 1 ]; do sleep 0.01; done; echo ready",
        read_only = byte(pid, memory.read_only),
        default = byte(pid, memory.default_read_only),
        reload = byte(pid, memory.reload),
    )?;
    let words = [
        "machine",
        "exec",
        "--no-terminal",
        "--timeout",
        &format!("{}s", order.patience.max(1)),
        &copy,
        "--",
        "sh",
        "-c",
        &script,
    ];
    let answer = vx::until(patience.saturating_sub(held.elapsed()), SHORT, || {
        vx::run(&words)
    })
    .context("the copy does not answer")?;
    ensure!(answer == "ready", "{answer}");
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

/// Whether a machine still has the connection.
fn has(machine: &str, flow: &Flow) -> Result<bool> {
    let end = |end: SocketAddrV4| {
        format!(
            "{:08X}:{:04X}",
            u32::from_le_bytes(end.ip().octets()),
            end.port()
        )
    };
    let count = vx::inside(
        machine,
        &format!(
            "awk '$2 == \"{}\" && $3 == \"{}\" && $4 != \"06\"' /proc/net/tcp | wc -l",
            end(flow.machine),
            end(flow.peer)
        ),
    )?;
    Ok(count != "0")
}

/// After the decision: until the client has hung up and nothing is left.
fn finish(cut: &Cut, away: &Away, clock: Option<&Clock>) -> Result<()> {
    let flow: Flow = away.flow.parse()?;
    after(cut, away, clock)?;
    for copy in vx::called("machine", &cut.name)? {
        // Gone is gone only when the copy itself says so, or no longer runs.
        loop {
            match has(&copy, &flow) {
                Ok(true) => {}
                Ok(false) => break,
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
    clean(cut)?;
    if let Some(clock) = clock {
        clock.say("the copy is removed");
    }
    Ok(())
}

fn clean(cut: &Cut) -> Result<()> {
    cut.clean()?;
    if valve::owner(cut.number).is_some() {
        valve::forget(cut.number)?;
    }
    valve::sweep();
    cut.end()
}

/// Finishes or undoes what a killed lift left.
pub fn settle(cut: &Cut, away: &Away) -> Result<()> {
    match valve::owner(cut.number) {
        Some(Owner::Copy) => finish(cut, away, None),
        Some(Owner::Nobody) => {
            valve::home(cut.number)?;
            clean(cut)
        }
        Some(Owner::Original) | None => clean(cut),
    }
}
