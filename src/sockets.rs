//! What processes have open, as the kernel lists it in /proc. The kernel of a
//! Virtax machine has no other way to ask it, and none to end a connection from
//! outside: so it is ended by one who holds it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;

use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::valve::Flow;

/// Established, or ended by one side while the other still has something to say.
const OPEN: [&str; 4] = ["01", "04", "05", "08"];
/// Of these the ones that somebody may still take: he has not ended them.
const NEW: [&str; 2] = ["01", "08"];
const LISTENS: &str = "0A";
/// Somebody has begun, and not said yet that he has heard the answer.
const BEGINS: &str = "03";
/// Somebody here has begun, and nobody has answered.
const UNANSWERED: &str = "02";
/// It has been ended here, and that is on its way.
const UNHEARD: [&str; 3] = ["04", "09", "0B"];
/// Its last segment is on its way, or lost: nobody has anything to say any more.
const PAST: [&str; 2] = ["06", "07"];

/// A TCP socket of a network.
struct Tcp {
    state: String,
    own: (IpAddr, u16),
    remote: (IpAddr, u16),
    /// Whether something has come that nobody has read.
    is_unread: bool,
}

impl Tcp {
    /// A connection over IPv4 that still has something to say.
    fn open(&self) -> Option<Flow> {
        OPEN.contains(&self.state.as_str()).then_some(())?;
        self.flow()
    }

    /// One that has only been asked for from here.
    fn unanswered(&self) -> Option<Flow> {
        (self.state == UNANSWERED).then_some(())?;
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
                is_unread: words.get(4)?.split(':').nth(1)?.contains(|one| one != '0'),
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
    held_by_all(Tcp::open, which)
}

/// The same of those that a process has begun, and nobody has answered yet.
pub fn unanswered(which: impl Fn(u64, Ipv4Addr) -> bool) -> Vec<Open> {
    held_by_all(Tcp::unanswered, which)
}

fn held_by_all(
    is_meant: impl Fn(&Tcp) -> Option<Flow>,
    which: impl Fn(u64, Ipv4Addr) -> bool,
) -> Vec<Open> {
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
            if let Some(flow) = tcp.get(&number).and_then(&is_meant)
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

/// Those of them who have said something already.
pub fn not_heard(process: u32) -> Vec<Flow> {
    let all = tcp(process).into_iter();
    let all = all.filter(|(number, one)| *number == 0 && one.is_unread);
    all.filter_map(|(_, one)| one.open()).collect()
}

/// The connections of which the kernel knows in the network of a process: those
/// that nobody holds any more as well, and those that only begin. Of these it is
/// said: it may be that nobody wants them.
pub fn known(process: u32) -> impl Iterator<Item = (Flow, bool)> {
    let is_known = |one: &Tcp| one.state != LISTENS && !PAST.contains(&one.state.as_str());
    let all = tcp(process).into_iter().map(|(_, one)| one);
    all.filter(is_known)
        .filter_map(|one| Some((one.flow()?, one.state == BEGINS)))
}

/// The connections that have been ended here, while the other end has not said yet that
/// it has heard that.
pub fn unheard(process: u32) -> HashSet<Flow> {
    let all = tcp(process).into_iter().map(|(_, one)| one);
    let all = all.filter(|one| UNHEARD.contains(&one.state.as_str()));
    all.filter_map(|one| one.flow()).collect()
}

/// The ports on which anybody in the network of a process listens.
pub fn doors(process: u32) -> BTreeSet<u16> {
    let all = tcp(process).into_iter();
    let all = all.filter(|(_, one)| one.state == LISTENS);
    all.map(|(_, one)| one.own.1).collect()
}

/// Who listens on one of these ports there, of those that this process sees.
pub fn listeners(process: u32, ports: &[u16]) -> BTreeSet<u32> {
    let all = tcp(process).into_iter();
    let all = all.filter(|(_, one)| one.state == LISTENS && ports.contains(&one.own.1));
    let doors: HashSet<u64> = all.map(|(number, _)| number).collect();
    let has_one = |one: &u32| held(*one).iter().any(|(number, _)| doors.contains(number));
    processes().filter(has_one).collect()
}

/// Whether somebody listens on this port of any address there.
pub fn is_open(process: u32, port: u16) -> bool {
    let is_open = |one: &Tcp| one.state == LISTENS && one.own.1 == port;
    let mut all = tcp(process).into_iter();
    all.any(|(_, one)| is_open(&one) && one.own.0.is_unspecified())
}

/// Who has said something last on a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Last {
    /// Nobody has said anything.
    Nobody,
    /// Its holder has.
    Own,
    /// The other end has.
    Other,
    /// The other end has, and its holder has not read all of it.
    Unread,
    /// The same, but the other end has gone since, and its holder has not looked
    /// for a while: he wants nothing from there.
    Left,
    /// Both, in the same tick of the kernel's clock.
    Both,
}

/// The other end has said that it says no more: the kernel's own number for it.
const LEFT: u8 = 8;
/// So many milliseconds are a while.
const A_WHILE: u32 = 1000;

impl Open {
    pub fn last(&self) -> io::Result<Last> {
        let mine = self.mine()?;
        let mut unread = 0_i32;
        // SAFETY: there is room for it.
        unsafe {
            done(libc::ioctl(mine.as_raw_fd(), libc::FIONREAD as _, &raw mut unread).into())?;
        }
        let info = info(&mine)?;
        // Since when, in milliseconds, and in how many segments.
        let (said, heard) = (info[11], info[13]);
        // How long it has taken to the other end and back, at least.
        let way = Duration::from_micros(info[37].into());
        let is_far = way > tick() && info[37] < u32::MAX;
        let (has_heard, has_said) = (info[38] > 0, info[39] > 0);
        let [state, ..] = info[0].to_ne_bytes();
        Ok(match (has_heard, has_said) {
            _ if unread > 0 && state == LEFT && heard >= A_WHILE => Last::Left,
            _ if unread > 0 => Last::Unread,
            (false, false) => Last::Nobody,
            (true, false) => Last::Other,
            (false, true) => Last::Own,
            // The other end cannot have heard that yet when it said its own.
            _ if said == heard && is_far => Last::Own,
            _ if said == heard => Last::Both,
            _ if said < heard => Last::Own,
            _ => Last::Other,
        })
    }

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
        let patience = 3000; // in milliseconds
        // SAFETY: shutdown has no conditions.
        unsafe {
            done(libc::shutdown(mine.as_raw_fd(), libc::SHUT_RDWR).into())?;
        }
        let _ = set_option(&mine, (libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT), patience);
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

/// Has the kernel say something to these clients that they answer without anybody
/// noticing. It is what it says by itself when a connection has been repaired, and it
/// can be had without that. The kernel can also ask whether somebody is still there,
/// but it counts how often he has not answered, and breaks the connection off after the
/// ninth time, or whatever its holder wants. Whoever has no network for some seconds
/// would lose it only as we ask so often. So that is for those who have said that nothing
/// more comes from them, as the other way is not, and only until two have got no answer.
/// What the holders have wanted before is what it stays with.
pub fn ask(all: &[Open]) {
    const ASKS: (i32, i32) = (libc::SOL_SOCKET, libc::SO_KEEPALIVE);
    const AFTER: (i32, i32) = (libc::IPPROTO_TCP, libc::TCP_KEEPIDLE);
    const TIMES: (i32, i32) = (libc::IPPROTO_TCP, libc::TCP_KEEPCNT);
    const REPAIRED: (i32, i32) = (libc::IPPROTO_TCP, libc::TCP_REPAIR);
    const REUSES: (i32, i32) = (libc::SOL_SOCKET, libc::SO_REUSEADDR);
    let begin = |one: &Open| {
        let mine = one.mine()?;
        let [state, .., unanswered] = info(&mine)?[0].to_ne_bytes();
        if state != LEFT {
            // Over this it forgets that somebody else may listen at the same port.
            let reuses = option(&mine, REUSES)?;
            set_option(&mine, REPAIRED, 0)?;
            set_option(&mine, REUSES, reuses)?;
            return Ok(None);
        }
        if i32::from(unanswered) + 1 >= option(&mine, TIMES)?.min(3) {
            return Ok(None);
        }
        let before = (option(&mine, ASKS)?, option(&mine, AFTER)?);
        set_option(&mine, ASKS, 1)?;
        // Now the kernel looks at how long it has been silent.
        set_option(&mine, AFTER, 1)?;
        io::Result::Ok(Some((mine, before)))
    };
    let asked = all.iter().filter_map(|one| begin(one).ok().flatten());
    let asked: Vec<_> = asked.collect();
    if !asked.is_empty() {
        thread::sleep(TO_ASK);
    }
    for (mine, (asks, after)) in asked {
        // In this order: or else it might ask once more.
        let _ = set_option(&mine, AFTER, after).and_then(|()| set_option(&mine, ASKS, asks));
    }
}

/// What the kernel says of a connection: its `struct tcp_info`, as far as Linux 4.6
/// has it, in words of four bytes.
type Info = [u32; 40];

/// How long a socket has to want something for the kernel to do it: its clock
/// ticks a hundred times a second, or more often.
const TO_ASK: Duration = Duration::from_millis(30);

/// How long the kernel says that it is the same moment.
fn tick() -> Duration {
    let mut tick = libc::timespec {
        tv_sec: 0,
        tv_nsec: 10_000_000,
    };
    // SAFETY: there is room for the time.
    unsafe { libc::clock_getres(libc::CLOCK_MONOTONIC_COARSE, &raw mut tick) };
    Duration::from_nanos(tick.tv_nsec.unsigned_abs())
}

fn info(socket: &OwnedFd) -> io::Result<Info> {
    let (mut info, mut long): (Info, _) = ([0; 40], size_of::<Info>() as libc::socklen_t);
    let (of, what, at) = (libc::IPPROTO_TCP, libc::TCP_INFO, info.as_mut_ptr().cast());
    // SAFETY: there is room for it, as much as said.
    done(unsafe { libc::getsockopt(socket.as_raw_fd(), of, what, at, &raw mut long) }.into())?;
    if (long as usize) < size_of::<Info>() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(info)
}

const LONG: libc::socklen_t = 4;

fn option(socket: &OwnedFd, (of, what): (i32, i32)) -> io::Result<i32> {
    let (mut is, mut long) = (0_i32, LONG);
    let at = (&raw mut is).cast();
    // SAFETY: there is room for it, as much as said.
    done(unsafe { libc::getsockopt(socket.as_raw_fd(), of, what, at, &raw mut long) }.into())?;
    Ok(is)
}

fn set_option(socket: &OwnedFd, (of, what): (i32, i32), to: i32) -> io::Result<()> {
    let at = (&raw const to).cast();
    // SAFETY: it is as long as said.
    done(unsafe { libc::setsockopt(socket.as_raw_fd(), of, what, at, LONG) }.into())?;
    Ok(())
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
        assert!(is_open(std::process::id(), port));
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
    fn it_is_known_who_has_said_something_last() {
        let at = TcpListener::bind("127.0.0.76:0").unwrap();
        let mut one = TcpStream::connect(at.local_addr().unwrap()).unwrap();
        let to: Ipv4Addr = "127.0.0.76".parse().unwrap();
        let ours = std::process::id();
        let port = at.local_addr().unwrap().port();
        let unheard = || {
            let all = not_heard(ours).into_iter();
            let all = all.filter(|flow| flow.machine.port() == port);
            // While other tests begin and end theirs the kernel may show one twice.
            all.collect::<HashSet<_>>().len()
        };
        assert_eq!(unheard(), 0);
        io::Write::write_all(&mut one, b"what?").unwrap();
        assert_eq!(unheard(), 1, "it has not been taken, and has asked");
        let (mut other, _) = at.accept().unwrap();
        assert_eq!(unheard(), 0);
        let last = || {
            let found = open(|_, remote| remote == to);
            assert_eq!(found.len(), 1);
            // This finds the client, from whose side it is the other way round.
            found[0].last().unwrap()
        };
        let tick = Duration::from_millis(30);
        assert_eq!(last(), Last::Own);
        thread::sleep(tick);
        io::Read::read_exact(&mut other, &mut [0; 5]).unwrap();
        io::Write::write_all(&mut other, b"that").unwrap();
        assert_eq!(last(), Last::Unread);
        io::Read::read_exact(&mut one, &mut [0; 4]).unwrap();
        assert_eq!(last(), Last::Other);
        thread::sleep(tick);
        io::Write::write_all(&mut one, b"more?").unwrap();
        assert_eq!(last(), Last::Own);
        io::Read::read_exact(&mut other, &mut [0; 5]).unwrap();
        let another = TcpStream::connect(at.local_addr().unwrap()).unwrap();
        let name = another.local_addr().unwrap().port();
        let found = open(|_, remote| remote == to);
        let found = found.iter().find(|one| one.flow.machine.port() == name);
        assert_eq!(found.unwrap().last().unwrap(), Last::Nobody);
        io::Write::write_all(&mut other, b"bye").unwrap();
        drop(other);
        assert_eq!(last_of_one(to, &one), Last::Unread, "it may be read yet");
        thread::sleep(Duration::from_millis(1100));
        assert_eq!(last_of_one(to, &one), Last::Left);
    }

    fn last_of_one(to: Ipv4Addr, one: &TcpStream) -> Last {
        let port = one.local_addr().unwrap().port();
        let found = open(|_, remote| remote == to);
        let found = found.iter().find(|one| one.flow.machine.port() == port);
        found.unwrap().last().unwrap()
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
