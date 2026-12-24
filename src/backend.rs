//! A PostgreSQL backend, seen from inside its machine. `lift` brings this
//! program there, so that nothing but PostgreSQL has to be installed.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use object::{Object, ObjectKind, ObjectSymbol};

use crate::netlink::Netlink;
use crate::valve::Flow;

const TICK: Duration = Duration::from_millis(2);

#[derive(Subcommand)]
pub enum Errand {
    /// Its one connection, if it may only read
    Look { pid: u32 },
    /// The machine's address a second time, where a copy keeps it
    Keep { address: Ipv4Addr },
    /// In the copy, once it has this address: the backend is there and may only
    /// read, and from now on no write is confirmed
    Receive {
        pid: u32,
        address: Ipv4Addr,
        data: PathBuf,
        /// In seconds
        patience: u64,
    },
    /// Whether the machine still has the connection
    Has { flow: Flow },
}

pub fn run(errand: &Errand) -> Result<String> {
    match errand {
        Errand::Look { pid } => {
            let memory = Memory::of(*pid)?;
            let flow = connection(*pid)?;
            ensure!(
                memory.is(memory.read_only)?,
                "the session's transaction is not READ ONLY"
            );
            Ok(flow.to_string())
        }
        Errand::Keep { address } => {
            let mut here = Netlink::open()?;
            let links = here.links()?;
            let loopback = links.iter().find(|link| link.name == "lo");
            let index = loopback.context("the machine has no loopback")?.index;
            match here.add_address(index, *address) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => {}
            }
            // Nobody but the card's own address asks the others who they are.
            fs::write("/proc/sys/net/ipv4/conf/all/arp_announce", "2")?;
            Ok(String::new())
        }
        Errand::Receive {
            pid,
            address,
            data,
            patience,
        } => {
            let end = Instant::now() + Duration::from_secs(*patience);
            let mut here = Netlink::open()?;
            until(end, "the copy does not get its address", || {
                let links = here.links()?;
                let mut own = links.iter().map(|link| here.address(link.index));
                Ok(own.any(|own| own.is_ok_and(|own| own == Some(*address))))
            })?;
            ensure!(
                fs::exists(format!("/proc/{pid}"))?,
                "the session had ended by itself"
            );
            let memory = Memory::of(*pid)?;
            ensure!(
                memory.is(memory.read_only)?,
                "the session is no longer read only"
            );
            let mut settings = OpenOptions::new()
                .append(true)
                .open(data.join("postgresql.auto.conf"))?;
            writeln!(
                settings,
                "default_transaction_read_only = on\nsynchronous_standby_names = '*'"
            )?;
            let postmaster = fs::read_to_string(data.join("postmaster.pid"))?;
            let postmaster = postmaster.lines().next().unwrap_or_default().parse()?;
            // SAFETY: kill has no conditions.
            unsafe { libc::kill(postmaster, libc::SIGHUP) };
            // A backend at work reads its settings before its next statement.
            until(end, "the session does not hear of the new settings", || {
                Ok(memory.is(memory.default_read_only)? || memory.is(memory.reload)?)
            })?;
            Ok(String::new())
        }
        Errand::Has { flow } => {
            let has = connections("self")?
                .iter()
                .any(|one| one.flow == Some(*flow) && !one.is_over);
            Ok(has.to_string())
        }
    }
}

fn until(end: Instant, or: &str, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    while !done()? {
        ensure!(Instant::now() < end, "{or}");
        thread::sleep(TICK);
    }
    Ok(())
}

/// Where PostgreSQL keeps what no view shows: in variables that its program
/// names for its extensions.
struct Memory {
    memory: File,
    read_only: u64,
    default_read_only: u64,
    reload: u64,
}

impl Memory {
    fn of(pid: u32) -> Result<Self> {
        let path = format!("/proc/{pid}/exe");
        let program = fs::read(&path).context("the session has ended")?;
        let program = object::File::parse(&*program).context("reading PostgreSQL's program")?;
        let base = if program.kind() == ObjectKind::Dynamic {
            let name = fs::read_link(&path)?.to_string_lossy().into_owned();
            let maps = fs::read_to_string(format!("/proc/{pid}/maps"))?;
            let first = maps.lines().find(|line| line.ends_with(&name));
            let start = first.and_then(|line| line.split('-').next());
            u64::from_str_radix(start.context("PostgreSQL's program is not mapped")?, 16)?
        } else {
            0
        };
        let at = |name: &str| {
            program
                .dynamic_symbols()
                .find(|symbol| symbol.name() == Ok(name) && symbol.is_definition())
                .map(|symbol| base + symbol.address())
                .with_context(|| format!("PostgreSQL's program does not name {name}"))
        };
        Ok(Self {
            memory: File::open(format!("/proc/{pid}/mem"))?,
            read_only: at("XactReadOnly")?,
            default_read_only: at("DefaultXactReadOnly")?,
            reload: at("ConfigReloadPending")?,
        })
    }

    fn is(&self, at: u64) -> Result<bool> {
        let mut byte = [0];
        self.memory.read_exact_at(&mut byte, at)?;
        Ok(byte == [1])
    }
}

struct Connection {
    /// Nothing for one over IPv6.
    flow: Option<Flow>,
    inode: u64,
    is_over: bool,
}

/// All TCP connections of a process's network.
fn connections(process: &str) -> Result<Vec<Connection>> {
    let mut all = vec![];
    for table in ["tcp", "tcp6"] {
        let table = fs::read_to_string(format!("/proc/{process}/net/{table}")).unwrap_or_default();
        for line in table.lines().skip(1) {
            let words: Vec<_> = line.split_whitespace().collect();
            let [_, own, peer, state, .., inode] = words.get(..10).unwrap_or_default() else {
                bail!("an odd line of the kernel's: {line}");
            };
            if *state == "0A" {
                continue; // it listens
            }
            all.push(Connection {
                flow: end(own)
                    .zip(end(peer))
                    .map(|(machine, peer)| Flow { machine, peer }),
                inode: inode.parse()?,
                is_over: *state == "06",
            });
        }
    }
    Ok(all)
}

/// One end, as the kernel writes it: an IPv4 address, by itself or in one of
/// IPv6.
fn end(text: &str) -> Option<SocketAddrV4> {
    let (address, port) = text.split_once(':')?;
    let address = match address.len() {
        8 => address,
        _ => address.strip_prefix("0000000000000000FFFF0000")?,
    };
    let address = u32::from_str_radix(address, 16).ok()?.to_ne_bytes();
    Some(SocketAddrV4::new(
        address.into(),
        u16::from_str_radix(port, 16).ok()?,
    ))
}

/// A backend's one TCP connection. More than one is refused, the copy could
/// not go on with the others.
fn connection(pid: u32) -> Result<Flow> {
    let mut own = vec![];
    for file in fs::read_dir(format!("/proc/{pid}/fd"))?.flatten() {
        let Ok(target) = fs::read_link(file.path()) else {
            continue; // closed meanwhile
        };
        let target = target.to_string_lossy();
        if let Some(inode) = target.strip_prefix("socket:[") {
            own.push(inode.trim_end_matches(']').parse::<u64>()?);
        }
    }
    let mut all = connections(&pid.to_string())?;
    all.retain(|one| own.contains(&one.inode));
    ensure!(
        all.len() == 1,
        "the session has {} TCP connections, and only one can go with it",
        all.len()
    );
    all[0]
        .flow
        .context("the session's connection is not over IPv4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_are_read_as_the_kernel_writes_them() {
        let end = |text| end(text).map(|end| end.to_string());
        assert_eq!(end("0200400A:1538").unwrap(), "10.64.0.2:5432");
        let mapped = "0000000000000000FFFF00000200400A:C0A8";
        assert_eq!(end(mapped).unwrap(), "10.64.0.2:49320");
        assert_eq!(end("00000000000000000000000001000000:1538"), None);
    }

    #[test]
    fn a_connection_of_our_own_is_found() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ours = std::net::TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let address = |address| match address {
            std::net::SocketAddr::V4(address) => address,
            std::net::SocketAddr::V6(_) => unreachable!("bound to IPv4"),
        };
        let flow = Flow {
            machine: address(ours.local_addr().unwrap()),
            peer: address(ours.peer_addr().unwrap()),
        };
        assert_eq!(run(&Errand::Has { flow }).unwrap(), "true");
        assert_eq!(connection(std::process::id()).unwrap(), flow);
        drop(ours);
        let _ = door.accept();
        assert!(connection(std::process::id()).is_err());
    }
}
