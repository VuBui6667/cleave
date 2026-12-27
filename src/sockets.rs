//! What processes have open, as the kernel lists it in /proc. The kernel of a
//! Virtax machine has no other way to ask it, and none to end a connection from
//! outside: so it is ended by one who holds it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::relay::Listens;
use crate::valve::Flow;

/// Established, or ended by one side while the other still has something to say.
const OPEN: [&str; 4] = ["01", "04", "05", "08"];
/// Of these the ones that somebody may still take: he has not ended them.
const NEW: [&str; 2] = ["01", "08"];
const LISTENS: &str = "0A";
/// Its last segment is on its way, or lost: nobody has anything to say any more.
const PAST: [&str; 2] = ["06", "07"];

/// A TCP socket of a network.
struct Tcp {
    state: String,
    own: (IpAddr, u16),
    remote: (IpAddr, u16),
}

impl Tcp {
    /// A connection over IPv4 that still has something to say.
    fn open(&self) -> Option<Flow> {
        OPEN.contains(&self.state.as_str()).then_some(())?;
        self.flow()
    }

    /// A connection over IPv4, however far it is.
    fn flow(&self) -> Option<Flow> {
        let end = |(address, port)| match address {
            IpAddr::V4(address) => Some(SocketAddrV4::new(address, port)),
            IpAddr::V6(_) => None,
        };
        Some(Flow {
            machine: end(self.own)?,
            peer: end(self.remote)?,
        })
    }
}

/// An address and a port as /proc writes them: words of the machine's own
/// order, in hexadecimal.
fn end(text: &str) -> Option<(IpAddr, u16)> {
    let (address, port) = text.split_once(':')?;
    let words = address.as_bytes().chunks(8).map(|word| {
        let word = u32::from_str_radix(std::str::from_utf8(word).ok()?, 16).ok()?;
        Some(word.to_ne_bytes())
    });
    let bytes = words.collect::<Option<Vec<_>>>()?.concat();
    let address = match <[u8; 4]>::try_from(&bytes[..]) {
        Ok(four) => Ipv4Addr::from(four).into(),
        Err(_) => IpAddr::from(Ipv6Addr::from(<[u8; 16]>::try_from(&bytes[..]).ok()?)),
    };
    Some((address.to_canonical(), u16::from_str_radix(port, 16).ok()?))
}

/// The TCP sockets in the network of a process, and their numbers. One that
/// nobody holds has none.
fn tcp(process: u32) -> Vec<(u64, Tcp)> {
    let mut all = vec![];
    for kind in ["tcp", "tcp6"] {
        let table = fs::read_to_string(format!("/proc/{process}/net/{kind}")).unwrap_or_default();
        all.extend(table.lines().skip(1).filter_map(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            let socket = Tcp {
                state: (*words.get(3)?).to_owned(),
                own: end(words.get(1)?)?,
                remote: end(words.get(2)?)?,
            };
            Some((words.get(9)?.parse().ok()?, socket))
        }));
    }
    all
}

/// The sockets that a process holds: their numbers, and its own for them.
fn held(process: u32) -> Vec<(u64, i32)> {
    let all = fs::read_dir(format!("/proc/{process}/fd"));
    let all = all.into_iter().flatten().flatten().filter_map(|entry| {
        let is = fs::read_link(entry.path()).ok()?;
        let number = is.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
        let own = entry.file_name().to_str()?.parse().ok()?;
        Some((number.parse().ok()?, own))
    });
    all.collect()
}

/// Where these processes of one container listen, for others than themselves.
pub fn listens(processes: &[u32]) -> Listens {
    let (mut ports, mut sockets) = (BTreeSet::new(), BTreeMap::new());
    let Some(first) = processes.first() else {
        return Listens::default();
    };
    let tcp: HashMap<_, _> = tcp(*first).into_iter().collect();
    let named = fs::read_to_string(format!("/proc/{first}/net/unix")).unwrap_or_default();
    let named = named.lines().filter_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let flags = u32::from_str_radix(words.get(3)?, 16).ok()?;
        let path = words.get(7).filter(|path| path.starts_with('/'))?;
        (flags & 0x10000 != 0).then_some((words.get(6)?.parse::<u64>().ok()?, *path))
    });
    let named: HashMap<_, _> = named.collect();
    for process in processes {
        let held = held(*process);
        let its = held.iter().filter_map(|(number, _)| tcp.get(number));
        let its = its.filter(|one| one.state == LISTENS && !one.own.0.is_loopback());
        let its: BTreeSet<u16> = its.map(|one| one.own.1).collect();
        if let Some(port) = its.first() {
            let paths = held.iter().filter_map(|(number, _)| named.get(number));
            sockets.extend(paths.map(|path| (Path::new(path).to_owned(), *port)));
        }
        ports.extend(its);
    }
    Listens {
        ports: ports.into_iter().collect(),
        sockets: sockets.into_iter().collect(),
    }
}

/// A connection, and one who holds it.
pub struct Open {
    number: u64,
    pub process: u32,
    /// All who hold it: a server may have given it to a child, and kept it.
    pub holders: BTreeSet<u32>,
    own: i32,
    pub flow: Flow,
}

/// All processes that this one sees.
pub fn processes() -> impl Iterator<Item = u32> {
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|entry| entry.file_name().to_str()?.parse().ok())
}

/// The number of the network that a process is in.
pub fn network(process: u32) -> Option<u64> {
    let is = fs::metadata(format!("/proc/{process}/ns/net"));
    is.ok().map(|is| is.ino())
}

/// The connections of all processes that are in such a network, and with such a
/// one at the other end; each of them once.
pub fn open(which: impl Fn(u64, Ipv4Addr) -> bool) -> Vec<Open> {
    let mut networks = HashMap::new();
    let mut all = BTreeMap::new();
    for process in processes() {
        let Some(network) = network(process) else {
            continue; // it has ended, or is one of the kernel's
        };
        let tcp = networks
            .entry(network)
            .or_insert_with(|| tcp(process).into_iter().collect::<HashMap<_, _>>());
        for (number, own) in held(process) {
            if let Some(flow) = tcp.get(&number).and_then(Tcp::open)
                && which(network, *flow.peer.ip())
            {
                let one = all.entry(number).or_insert_with(|| Open {
                    number,
                    process,
                    holders: BTreeSet::new(),
                    own,
                    flow,
                });
                one.holders.insert(process);
            }
        }
    }
    all.into_values().collect()
}

/// The connections in the network of a process that nobody holds yet: whoever
/// listens there has not taken them.
pub fn not_taken(process: u32) -> Vec<Flow> {
    let all = tcp(process).into_iter();
    let all = all.filter(|(number, one)| *number == 0 && NEW.contains(&one.state.as_str()));
    all.filter_map(|(_, one)| one.open()).collect()
}

/// The connections of which the kernel knows in the network of a process: those
/// that only begin as well, and those that nobody holds any more.
pub fn known(process: u32) -> Vec<Flow> {
    let is_known = |one: &Tcp| one.state != LISTENS && !PAST.contains(&one.state.as_str());
    let all = tcp(process).into_iter().map(|(_, one)| one);
    all.filter(is_known).filter_map(|one| one.flow()).collect()
}

/// The ports on which anybody in the network of a process listens.
pub fn doors(process: u32) -> BTreeSet<u16> {
    let all = tcp(process).into_iter();
    let all = all.filter(|(_, one)| one.state == LISTENS);
    all.map(|(_, one)| one.own.1).collect()
}

impl Open {
    /// Ends the connection in both directions, as its holder could: whoever
    /// reads there, at either end, is told that it is over.
    pub fn end(&self) -> io::Result<()> {
        // SAFETY: shutdown has no conditions.
        done(unsafe { libc::shutdown(self.mine()?.as_raw_fd(), libc::SHUT_RDWR) }.into())?;
        Ok(())
    }

    /// The same where another machine has the connection by now. Who is at the
    /// other end is not told, and never says that he has heard it. The kernel
    /// would go on telling him for minutes, and answer him if he came back.
    pub fn leave(&self) -> io::Result<()> {
        let mine = self.mine()?;
        let patience: libc::c_uint = 3000; // in milliseconds
        // SAFETY: shutdown has no conditions, and the option is as long as said.
        unsafe {
            done(libc::shutdown(mine.as_raw_fd(), libc::SHUT_RDWR).into())?;
            let (of, what) = (libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT);
            let long = libc::socklen_t::try_from(size_of_val(&patience)).expect("four");
            libc::setsockopt(
                mine.as_raw_fd(),
                of,
                what,
                (&raw const patience).cast(),
                long,
            );
        }
        Ok(())
    }

    /// The holder's socket, for this process as well.
    fn mine(&self) -> io::Result<OwnedFd> {
        // SAFETY: neither call has conditions, and each gives a descriptor of
        // our own.
        let mine = unsafe {
            let holder = done(libc::syscall(libc::SYS_pidfd_open, self.process, 0))?;
            let holder = OwnedFd::from_raw_fd(holder);
            let mine = libc::syscall(libc::SYS_pidfd_getfd, holder.as_raw_fd(), self.own, 0);
            OwnedFd::from_raw_fd(done(mine)?)
        };
        // By now its holder may call something else by that number.
        let is = File::from(mine.try_clone()?).metadata()?.ino();
        if is != self.number {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(mine)
    }
}

fn done(result: i64) -> io::Result<i32> {
    match i32::try_from(result) {
        Ok(result) if result >= 0 => Ok(result),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::os::unix::net::UnixListener;

    #[test]
    fn an_address_is_read_as_the_kernel_writes_it() {
        let v4 = "10.9.0.3".parse().unwrap();
        let word = u32::from_ne_bytes([10, 9, 0, 3]);
        assert_eq!(end(&format!("{word:08X}:1538")), Some((v4, 5432)));
        let mapped = format!("{:024}{word:08X}:1538", 0);
        let mapped = mapped.replacen(&"0".repeat(8), "00000000", 1);
        let mark = u32::from_ne_bytes([0, 0, 0xff, 0xff]);
        let mapped = format!("{}{mark:08X}{}", &mapped[..16], &mapped[24..]);
        assert_eq!(end(&mapped), Some((v4, 5432)));
        assert_eq!(end("nothing"), None);
    }

    #[test]
    fn it_is_known_where_a_process_listens() {
        let [open, own] = ["0.0.0.0:0", "127.0.0.1:0"].map(|at| TcpListener::bind(at).unwrap());
        let port = |one: &TcpListener| one.local_addr().unwrap().port();
        let path = std::env::temp_dir().join(format!("cleave-test-{}", std::process::id()));
        let named = UnixListener::bind(&path).unwrap();
        let found = listens(&[std::process::id()]);
        std::fs::remove_file(&path).unwrap();
        assert!(found.ports.contains(&port(&open)));
        assert!(
            !found.ports.contains(&port(&own)),
            "nobody else comes there"
        );
        let of_it = found.sockets.iter().find(|(at, _)| *at == path);
        assert_eq!(of_it.map(|(_, port)| *port), found.ports.first().copied());
        drop(named);
    }

    /// A server written for Go 1.24 or later asks for MPTCP, and speaks TCP with
    /// whoever does not know it.
    #[test]
    fn a_server_that_listens_for_mptcp_is_like_the_others() {
        // SAFETY: neither call has conditions, and the first gives a descriptor
        // of our own.
        let at = unsafe {
            let at = libc::socket(libc::AF_INET, libc::SOCK_STREAM, libc::IPPROTO_MPTCP);
            if at < 0 {
                return; // a kernel without it, where Go takes TCP
            }
            assert_eq!(libc::listen(at, 1), 0);
            TcpListener::from_raw_fd(at)
        };
        let port = at.local_addr().unwrap().port();
        let found = listens(&[std::process::id()]);
        assert!(found.ports.contains(&port));
        let mut one = TcpStream::connect(("127.0.0.79", port)).unwrap();
        let (mut other, _) = at.accept().unwrap();
        let to: Ipv4Addr = "127.0.0.79".parse().unwrap();
        let found = open(|_, remote| remote == to);
        assert_eq!(found.len(), 1);
        found[0].end().unwrap();
        for end in [&mut one, &mut other] {
            assert_eq!(io::Read::read(end, &mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn a_connection_is_found_and_ended() {
        let at = TcpListener::bind("127.0.0.77:0").unwrap();
        let mut one = TcpStream::connect(at.local_addr().unwrap()).unwrap();
        let (mut other, _) = at.accept().unwrap();
        let own = network(std::process::id()).unwrap();
        let to: Ipv4Addr = "127.0.0.77".parse().unwrap();
        let found = open(|network, remote| network == own && remote == to);
        assert_eq!(found.len(), 1, "only one has this one at its other end");
        found[0].end().unwrap();
        for end in [&mut one, &mut other] {
            assert_eq!(io::Read::read(end, &mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn one_that_waits_for_the_last_answer_is_open() {
        let at = TcpListener::bind("127.0.0.78:0").unwrap();
        let mut one = TcpStream::connect(at.local_addr().unwrap()).unwrap();
        let (other, _) = at.accept().unwrap();
        one.shutdown(std::net::Shutdown::Write).unwrap();
        let to: Ipv4Addr = "127.0.0.78".parse().unwrap();
        let found = open(|_, remote| remote == to);
        assert_eq!(found.len(), 1);
        found[0].end().unwrap();
        assert_eq!(io::Read::read(&mut one, &mut [0]).unwrap(), 0);
        // By the same number its holder has something else now.
        let another = TcpListener::bind("127.0.0.1:0").unwrap();
        let stale = Open {
            own: another.as_raw_fd(),
            ..found.into_iter().next().unwrap()
        };
        assert!(stale.end().is_err());
        drop(other);
    }
}
