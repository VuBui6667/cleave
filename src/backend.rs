//! A PostgreSQL backend, seen from inside its machine. `lift` brings this
//! program there, so that nothing but PostgreSQL has to be installed.

use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use object::{Object, ObjectKind, ObjectSection, ObjectSymbol, ReadCache};

use crate::netlink::Netlink;
use crate::valve::Flow;

const TICK: Duration = Duration::from_millis(2);
/// With which of its addresses the machine asks others who they are.
const ARP_ANNOUNCE: &str = "/proc/sys/net/ipv4/conf/all/arp_announce";
/// What every transaction of PostgreSQL begins with, and nothing else calls.
const BEGIN: &str = "AtStart_GUC";
/// Two instructions of x86-64. How far it is follows, from behind them.
const CALL: u8 = 0xe8;
const JUMP: u8 = 0xe9;

#[derive(Subcommand)]
pub enum Errand {
    /// Its one connection, if it may leave
    Look {
        #[command(flatten)]
        session: Session,
    },
    /// The machine's address a second time, where a copy keeps it
    Keep {
        address: Ipv4Addr,
        /// Where the session's program is
        place: PathBuf,
    },
    /// That address no more, unless another session needs it
    Release { address: Ipv4Addr, place: PathBuf },
    /// In the copy, once it has this address: the session is there and may
    /// leave, and ends with its transaction
    Receive {
        #[command(flatten)]
        session: Session,
        flow: Flow,
        address: Ipv4Addr,
        /// In seconds
        patience: u64,
    },
    /// Whether the machine still has the connection
    Has { flow: Flow },
}

/// A session, as PostgreSQL knows it.
#[derive(Args)]
pub struct Session {
    pid: u32,
    /// The server's data directory
    data: PathBuf,
    /// Its virtual transaction
    transaction: String,
}

pub fn run(errand: &Errand) -> Result<String> {
    match errand {
        Errand::Look { session } => {
            let look = || {
                let memory = Memory::of(session.pid)?;
                session.may_leave(&memory)?;
                memory.can_end()?;
                let flow = connection(session.pid)?;
                ensure!(
                    is_outside(flow)?,
                    "the session comes from inside the machine, or by another way than its card"
                );
                Ok(flow)
            };
            let flow = look().or_else(|error| {
                // One that ends while it is looked at has nothing to show.
                ensure!(session.is_there()?, "the session has ended");
                Err(error)
            })?;
            Ok(flow.to_string())
        }
        Errand::Keep { address, place } => {
            let all = place.parent().context("no place")?;
            let turn = File::open(all)?;
            turn.lock()?;
            fs::write(place.join("keeps"), "")?;
            let before = all.join("arp_announce");
            if !before.exists() {
                fs::write(before, fs::read(ARP_ANNOUNCE)?)?;
            }
            let mut here = Netlink::open()?;
            let index = loopback(&mut here)?;
            here.add_address(index, *address, 32)?;
            // Nobody but the card's own address asks the others who they are.
            fs::write(ARP_ANNOUNCE, "2")?;
            Ok(String::new())
        }
        Errand::Release { address, place } => {
            let all = place.parent().context("no place")?;
            let turn = File::open(all)?;
            turn.lock()?;
            match fs::remove_file(place.join("keeps")) {
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
                done => done?,
            }
            let mut others = fs::read_dir(all)?.flatten();
            if !others.any(|other| other.path().join("keeps").exists()) {
                let mut here = Netlink::open()?;
                let index = loopback(&mut here)?;
                here.remove_addresses(|one| one.link == index && one.own == Some(*address))?;
                let before = all.join("arp_announce");
                fs::write(ARP_ANNOUNCE, fs::read(&before)?)?;
                fs::remove_file(before)?;
            }
            Ok(String::new())
        }
        Errand::Receive {
            session,
            flow,
            address,
            patience,
        } => {
            let end = Instant::now() + Duration::from_secs(*patience);
            receive(session, *flow, *address, end)?;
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

fn loopback(here: &mut Netlink) -> Result<u32> {
    let links = here.links()?;
    let loopback = links.iter().find(|link| link.name == "lo");
    Ok(loopback.context("the machine has no loopback")?.index)
}

/// Whether the client is beyond the card that has the connection's address.
/// What goes another way is not seen outside, where a connection is handed over.
fn is_outside(flow: Flow) -> Result<bool> {
    let mut here = Netlink::open()?;
    let loopback = loopback(&mut here)?; // which may have that address too
    let way = here.way(*flow.peer.ip())?;
    let own = here.addresses()?.into_iter();
    let mut own = own.filter(|one| one.own == Some(*flow.machine.ip()) && one.link != loopback);
    Ok(own.any(|one| Some(one.link) == way))
}

fn receive(session: &Session, flow: Flow, address: Ipv4Addr, end: Instant) -> Result<()> {
    let mut here = Netlink::open()?;
    let mut has = |address| -> Result<bool> {
        let all = here.addresses()?;
        Ok(all.iter().any(|one| one.own == Some(address)))
    };
    until(end, "the copy does not get its address", || has(address))?;
    ensure!(session.is_there()?, "the session had ended by itself");
    ensure!(
        has(*flow.machine.ip())? && connection(session.pid)? == flow,
        "the connection is not in the copy"
    );
    // First no other transaction can begin, and then this one is looked at.
    let memory = Memory::of(session.pid)?;
    memory.make_it_the_last()?;
    session
        .may_leave(&memory)
        .context("the session has changed meanwhile")?;
    // The way to the client may take smaller packets than the card, and whoever
    // says so says it to the original.
    fs::write("/proc/sys/net/ipv4/tcp_mtu_probing", "1")?;
    Ok(())
}

fn until(end: Instant, or: &str, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    while !done()? {
        ensure!(Instant::now() < end, "{or}");
        thread::sleep(TICK);
    }
    Ok(())
}

impl Session {
    fn is_there(&self) -> Result<bool> {
        Ok(fs::exists(format!("/proc/{}", self.pid))?)
    }

    /// It only reads, will go on doing so, and nobody else needs it.
    fn may_leave(&self, memory: &Memory) -> Result<()> {
        ensure!(
            memory.is("XactReadOnly")?,
            "the session's transaction is not READ ONLY"
        );
        // Within a savepoint it may be so for the moment only.
        ensure!(
            memory.read::<8>("CurTransactionResourceOwner")?
                == memory.read("TopTransactionResourceOwner")?,
            "the session is within a savepoint"
        );
        // Until then it may still say READ WRITE, and it would see another
        // moment than it does here.
        ensure!(
            memory.is("FirstSnapshotSet")?,
            "the session's transaction has not read anything yet"
        );
        let (backend, transaction) = self.transaction.split_once('/').context("no transaction")?;
        let (backend, transaction): (u32, u32) = (backend.parse()?, transaction.parse()?);
        let snapshot = format!("{backend:08X}-{transaction:08X}-");
        let mut snapshots = fs::read_dir(self.data.join("pg_snapshots"))?.flatten();
        ensure!(
            !snapshots.any(|one| one.file_name().to_string_lossy().starts_with(&snapshot)),
            "other sessions read by its snapshot, as those of `pg_dump -j` do, and rely on its locks"
        );
        if let Some(file) = self.writes()? {
            bail!("the session writes {}", file.display());
        }
        ensure!(!self.has_children()?, "the session has started a program");
        Ok(())
    }

    /// Not every kernel has a list of them.
    fn has_children(&self) -> Result<bool> {
        for process in fs::read_dir("/proc")?.flatten() {
            let Ok(is) = fs::read_to_string(process.path().join("stat")) else {
                continue; // not one, or gone
            };
            // Behind its name, in which there may be anything: how it is, and
            // whose child.
            let behind = is.rsplit(')').next().unwrap_or_default();
            if behind.split_whitespace().nth(1) == Some(&self.pid.to_string()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// A file outside of PostgreSQL's own that it writes: the rest of it would
    /// come into the copy's.
    fn writes(&self) -> Result<Option<PathBuf>> {
        let spaces = fs::read_dir(self.data.join("pg_tblspc"));
        let spaces = spaces.into_iter().flatten().flatten();
        let own: Vec<PathBuf> = [self.data.clone(), self.data.join("pg_wal")]
            .into_iter()
            .chain(spaces.map(|space| space.path()))
            .filter_map(|path| path.canonicalize().ok())
            .collect();
        for file in fs::read_dir(format!("/proc/{}/fd", self.pid))?.flatten() {
            let number = file.file_name().to_string_lossy().into_owned();
            let path = file.path();
            let (Ok(is), Ok(file)) = (path.metadata(), fs::read_link(&path)) else {
                continue; // closed meanwhile
            };
            // The first three are the server's, and may be its log.
            if number.parse::<u32>()? > 2
                && is.is_file()
                && !own.iter().any(|own| file.starts_with(own))
                && is_written(&format!("/proc/{}/fdinfo/{number}", self.pid))
            {
                return Ok(Some(file));
            }
        }
        Ok(None)
    }
}

/// Whether an open file is open for writing.
fn is_written(info: &str) -> bool {
    let info = fs::read_to_string(info).unwrap_or_default();
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    let flags = flags.and_then(|flags| i32::from_str_radix(flags.trim(), 8).ok());
    flags.is_some_and(|flags| flags & libc::O_ACCMODE != libc::O_RDONLY)
}

/// A PostgreSQL program, of which only what is asked for is read.
type Program<'a> = object::File<'a, &'a ReadCache<File>>;

/// What a backend keeps in variables that no view shows. Its program names
/// them, for its extensions.
struct Memory {
    process: u32,
    memory: File,
    places: Vec<(&'static str, u64)>,
}

impl Memory {
    const NAMES: [&str; 9] = [
        "XactReadOnly",
        "FirstSnapshotSet",
        "CurTransactionResourceOwner",
        "TopTransactionResourceOwner",
        "IdleSessionTimeout", // since 14
        "ProcDiePending",
        "InterruptPending",
        "ProcessInterrupts",
        BEGIN,
    ];

    fn of(process: u32) -> Result<Self> {
        let path = format!("/proc/{process}/exe");
        let program = ReadCache::new(File::open(&path)?);
        let program = Program::parse(&program).context("reading PostgreSQL's program")?;
        let base = if program.kind() == ObjectKind::Dynamic {
            let name = fs::read_link(&path)?.to_string_lossy().into_owned();
            let maps = fs::read_to_string(format!("/proc/{process}/maps"))?;
            let first = maps.lines().find(|line| line.ends_with(&name));
            let start = first.and_then(|line| line.split('-').next());
            u64::from_str_radix(start.context("PostgreSQL's program is not mapped")?, 16)?
        } else {
            0
        };
        let named = program
            .dynamic_symbols()
            .filter(ObjectSymbol::is_definition);
        let places: Vec<_> = named
            .filter_map(|symbol| {
                let name = Self::NAMES.iter().find(|name| symbol.name() == Ok(name))?;
                Some((*name, base + symbol.address()))
            })
            .collect();
        for name in Self::NAMES {
            ensure!(
                places.iter().any(|(known, _)| *known == name),
                "this PostgreSQL has no {name}: it has to be version 14 or later"
            );
        }
        Ok(Self {
            process,
            memory: File::open(format!("/proc/{process}/mem"))?,
            places,
        })
    }

    fn place(&self, name: &str) -> u64 {
        let place = self.places.iter().find(|(known, _)| *known == name);
        place.expect("one of the names").1
    }

    fn read<const SIZE: usize>(&self, name: &str) -> Result<[u8; SIZE]> {
        let mut bytes = [0; SIZE];
        self.memory.read_exact_at(&mut bytes, self.place(name))?;
        Ok(bytes)
    }

    fn is(&self, name: &str) -> Result<bool> {
        Ok(self.read(name)? == [1])
    }

    /// Whether a transaction of this program can be made its last one: a
    /// compiler may have put what they begin with into its caller.
    fn can_end(&self) -> Result<()> {
        ensure!(
            cfg!(target_arch = "x86_64"),
            "a session can only leave a machine that is x86-64"
        );
        let program = ReadCache::new(File::open(format!("/proc/{}/exe", self.process))?);
        let program = Program::parse(&program)?;
        let text = program.section_by_name(".text").context("no code")?;
        let mut symbols = program.dynamic_symbols();
        let begin = symbols.find(|symbol| symbol.name() == Ok(BEGIN));
        let begin = begin.context("no beginning")?.address();
        let is_called = text.data()?.windows(5).zip(text.address()..);
        let is_called = is_called.filter(|(code, _)| code[0] == CALL);
        let is_called = is_called.map(|(code, at)| {
            let far = i32::from_le_bytes([code[1], code[2], code[3], code[4]]);
            (at + 5).wrapping_add_signed(far.into())
        });
        ensure!(
            is_called.into_iter().any(|called| called == begin),
            "this PostgreSQL is built in a way that is not known here: nothing calls its {BEGIN}"
        );
        Ok(())
    }

    /// The transaction that the backend is in becomes its last one.
    ///
    /// Who says something later would say it to a machine that is thrown away:
    /// he would read what was, and be told that he has written.
    fn make_it_the_last(&self) -> Result<()> {
        let memory = format!("/proc/{}/mem", self.process);
        let memory = OpenOptions::new().write(true).open(memory)?;
        // Who says nothing more does not stay: a session that has been idle for
        // a millisecond, outside of a transaction, ends.
        memory.write_all_at(&1_u32.to_le_bytes(), self.place("IdleSessionTimeout"))?;
        // Who is faster than that, or has sent more together with the last words
        // of this transaction, does not get into another: what they all begin
        // with now does what PostgreSQL does when somebody terminates a session.
        let begin = self.place(BEGIN);
        let mut code: Vec<u8> = vec![];
        let far = |to: &str, from: usize| -> Result<[u8; 4]> {
            let from = begin + u64::try_from(from)?;
            let far = self.place(to).wrapping_sub(from).cast_signed();
            Ok(i32::try_from(far)?.to_le_bytes())
        };
        for flag in ["ProcDiePending", "InterruptPending"] {
            let next = code.len() + 10;
            code.extend([0xc7, 0x05]); // mov dword ptr [rip + far], 1
            code.extend(far(flag, next)?);
            code.extend(1_u32.to_le_bytes());
        }
        let next = code.len() + 5;
        code.push(JUMP);
        code.extend(far("ProcessInterrupts", next)?);
        Ok(memory.write_all_at(&code, begin)?)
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
