//! The kernel's networking, by the few messages that a half of a machine needs.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::thread;

const LINKINFO: u16 = 18;
const PROTINFO: u16 = 12 | 0x8000;
/// Not the usual one, on which the machine may have tunnels of its own.
pub const TUNNEL_PORT: u16 = 14789;
/// By how much a packet grows in a tunnel: a hardware address for each end, and
/// the heads of VXLAN, UDP and IPv4.
pub const TUNNEL_HEADS: u32 = 14 + 8 + 8 + 20;
/// The kind of our own frames: one that is kept free for experiments.
const FRAME: u16 = 0x88b5;

pub type Mac = [u8; 6];

pub struct Link {
    pub index: u32,
    pub name: String,
    pub mtu: u32,
    /// The bridge it is a port of.
    pub master: Option<u32>,
    /// The other end of a pair, by its index where that one is, if that is in
    /// another network.
    pub peer: Option<u32>,
}

/// Our end of a VXLAN tunnel, to be.
pub struct Tunnel<'a> {
    pub name: &'a str,
    pub number: u32,
    /// It sends from this address and from no other. Whoever copies the machine
    /// later copies the tunnel too, but has another address: that end is dead.
    pub own: Ipv4Addr,
    /// Where the other end is. One that does not know it answers whoever
    /// speaks to it; one that knows it is not told otherwise.
    pub to: Option<Ipv4Addr>,
    /// A hardware address of its own.
    pub mac: Option<Mac>,
    /// The bridge it is a port of, by its index, and the largest packet there.
    pub bridge: Option<(u32, u32)>,
}

/// An address of a link.
pub struct Address {
    pub link: u32,
    /// Nothing for one of IPv6.
    pub own: Option<Ipv4Addr>,
    /// How many bits of it are the network's.
    pub bits: u8,
    body: Vec<u8>,
}

/// Who has an address, on a link.
#[derive(Clone)]
pub struct Neighbour {
    pub link: u32,
    pub address: Ipv4Addr,
    pub mac: Mac,
}

struct Message(Vec<u8>);

impl Message {
    fn new(kind: u16, flags: i32, body: &[u8]) -> Self {
        let flags = u16::try_from(flags | libc::NLM_F_REQUEST).expect("16 bits of flags");
        let mut bytes = vec![0; 16]; // length, kind, flags, number, sender
        bytes[4..6].copy_from_slice(&kind.to_ne_bytes());
        bytes[6..8].copy_from_slice(&flags.to_ne_bytes());
        bytes.extend(body);
        Self(bytes)
    }

    fn with(self, kind: u16, value: &[u8]) -> Self {
        self.within(kind, |mut message| {
            message.0.extend(value);
            message
        })
    }

    fn within(mut self, kind: u16, inner: impl FnOnce(Self) -> Self) -> Self {
        let start = self.0.len();
        self.0.extend([0, 0]);
        self.0.extend(kind.to_ne_bytes());
        let mut all = inner(self);
        let length = u16::try_from(all.0.len() - start).expect("a short attribute");
        all.0[start..start + 2].copy_from_slice(&length.to_ne_bytes());
        all.0.resize(all.0.len().next_multiple_of(4), 0);
        all
    }
}

fn number(bytes: &[u8]) -> u32 {
    let mut four = [0; 4];
    let length = bytes.len().min(4);
    four[..length].copy_from_slice(&bytes[..length]);
    u32::from_ne_bytes(four)
}

fn attributes(mut bytes: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let length = usize::from(u16::from_ne_bytes(bytes.get(..2)?.try_into().ok()?));
        let kind = u16::from_ne_bytes(bytes.get(2..4)?.try_into().ok()?);
        let value = bytes.get(4..length)?;
        bytes = bytes.get(length.next_multiple_of(4)..).unwrap_or_default();
        Some((kind & 0x3fff, value))
    })
}

/// A link's message starts with this.
fn link(family: i32, index: u32, up: Option<bool>) -> [u8; 16] {
    let mut body = [0; 16]; // family, type, index, flags, which flags
    body[0] = u8::try_from(family).expect("a small number");
    body[4..8].copy_from_slice(&index.to_ne_bytes());
    if let Some(up) = up {
        body[8] = u8::from(up);
        body[12] = 1;
    }
    body
}

/// Runs something on a thread that is in the network of a process.
pub fn inside<T: Send>(process: u32, work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    let network = File::open(format!("/proc/{process}/ns/net"))?;
    thread::scope(|scope| {
        let there = scope.spawn(|| {
            // SAFETY: an open descriptor; only this thread goes there.
            match unsafe { libc::setns(network.as_raw_fd(), libc::CLONE_NEWNET) } {
                0 => work(),
                _ => Err(Error::last_os_error()),
            }
        });
        there.join().expect("no panic")
    })
}

/// It keeps talking to the network it was opened in.
pub struct Netlink {
    socket: OwnedFd,
    last: u32,
}

impl AsRawFd for Netlink {
    fn as_raw_fd(&self) -> i32 {
        self.socket.as_raw_fd()
    }
}

impl Netlink {
    pub fn open() -> Result<Self> {
        Self::listening(0)
    }

    /// Also hears of what happens in these groups.
    pub fn listening(groups: i32) -> Result<Self> {
        // SAFETY: socket has no conditions, and gives a descriptor of our own.
        let socket = unsafe {
            let socket = libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                libc::NETLINK_ROUTE,
            );
            if socket < 0 {
                return Err(Error::last_os_error());
            }
            OwnedFd::from_raw_fd(socket)
        };
        // SAFETY: all zeros is a valid address, whose size is given.
        let bound = unsafe {
            let mut address: libc::sockaddr_nl = std::mem::zeroed();
            address.nl_family = u16::try_from(libc::AF_NETLINK).expect("a small number");
            address.nl_groups = groups.cast_unsigned();
            libc::bind(
                socket.as_raw_fd(),
                (&raw const address).cast(),
                libc::socklen_t::try_from(size_of_val(&address)).expect("a small number"),
            )
        };
        if bound != 0 {
            return Err(Error::last_os_error());
        }
        Ok(Self { socket, last: 0 })
    }

    /// Takes what has been heard, whatever it is.
    pub fn drain(&self) {
        let mut buffer = [0_u8; 8192];
        // SAFETY: the buffer is as long as is said.
        while unsafe {
            libc::recv(
                self.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                libc::MSG_DONTWAIT,
            )
        } > 0
        {}
    }

    /// Sends a message, and gives the bodies of the answers.
    fn ask(&mut self, mut message: Message) -> Result<Vec<Vec<u8>>> {
        self.last += 1;
        let length = u32::try_from(message.0.len()).expect("a short message");
        message.0[..4].copy_from_slice(&length.to_ne_bytes());
        message.0[8..12].copy_from_slice(&self.last.to_ne_bytes());
        // SAFETY: the bytes are as many as is said.
        let sent = unsafe {
            libc::send(
                self.as_raw_fd(),
                message.0.as_ptr().cast(),
                message.0.len(),
                0,
            )
        };
        if sent < 0 {
            return Err(Error::last_os_error());
        }
        let mut answers = vec![];
        let mut buffer = vec![0_u8; 1 << 17];
        loop {
            // SAFETY: the buffer is as long as is said.
            let got = unsafe {
                libc::recv(
                    self.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    0,
                )
            };
            let Ok(got) = usize::try_from(got) else {
                return Err(Error::last_os_error());
            };
            let mut rest = &buffer[..got];
            while rest.len() >= 16 {
                let length = number(rest) as usize;
                let (kind, about) = (number(&rest[4..6]), number(&rest[8..12]));
                let body = rest.get(16..length).unwrap_or_default();
                match kind {
                    _ if about != self.last => {} // to an earlier question
                    2 => {
                        return match number(body).cast_signed() {
                            0 => Ok(answers),
                            error => Err(Error::from_raw_os_error(-error)),
                        };
                    }
                    3 => return Ok(answers),
                    _ => answers.push(body.to_vec()),
                }
                rest = rest.get(length.next_multiple_of(4)..).unwrap_or_default();
            }
        }
    }

    fn order(&mut self, message: Message) -> Result<()> {
        self.ask(message).map(|_| ())
    }

    pub fn links(&mut self) -> Result<Vec<Link>> {
        let all = Message::new(libc::RTM_GETLINK, libc::NLM_F_DUMP, &link(0, 0, None));
        let read = |body: &Vec<u8>| {
            let mut link = Link {
                index: number(body.get(4..8)?),
                name: String::new(),
                mtu: 0,
                master: None,
                peer: None,
            };
            let mut elsewhere = false;
            for (kind, value) in attributes(body.get(16..)?) {
                match kind {
                    3 => {
                        link.name = String::from_utf8_lossy(value).trim_end_matches('\0').into();
                    }
                    4 => link.mtu = number(value),
                    5 => link.peer = Some(number(value)).filter(|peer| *peer != 0),
                    10 => link.master = Some(number(value)),
                    37 => elsewhere = true,
                    _ => {}
                }
            }
            link.peer = link.peer.filter(|_| elsewhere);
            Some(link)
        };
        Ok(self.ask(all)?.iter().filter_map(read).collect())
    }

    pub fn set_mac(&mut self, index: u32, mac: Mac) -> Result<()> {
        let body = link(0, index, None);
        self.order(Message::new(libc::RTM_NEWLINK, libc::NLM_F_ACK, &body).with(1, &mac))
    }

    /// The largest packet that goes out by a link in one piece.
    pub fn set_mtu(&mut self, index: u32, mtu: u32) -> Result<()> {
        let body = link(0, index, None);
        let order = Message::new(libc::RTM_NEWLINK, libc::NLM_F_ACK, &body);
        self.order(order.with(4, &mtu.to_ne_bytes()))
    }

    /// Whether a port of a bridge carries anything. Out of the bridge or into
    /// it nothing passes a port whose cable is pulled, and the bridge forgets
    /// whom it has seen there; what is behind the port notices nothing.
    pub fn set_cable(&mut self, port: u32, plugged: bool) -> Result<()> {
        let body = link(libc::AF_BRIDGE, port, None);
        let state = if plugged { 3 } else { 0 }; // forwarding, disabled
        self.order(
            Message::new(libc::RTM_SETLINK, libc::NLM_F_ACK, &body).within(PROTINFO, |inner| {
                let inner = inner.with(1, &[state]);
                if plugged { inner } else { inner.with(24, &[]) }
            }),
        )
    }

    /// Makes our end of a tunnel. One that is there already goes from now on
    /// from here to there, without a pause.
    pub fn tunnel(&mut self, tunnel: &Tunnel) -> Result<()> {
        match self.order(tunnel.message(true)) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                self.order(tunnel.message(false))
            }
            done => done,
        }
    }

    pub fn remove_link(&mut self, index: u32) -> Result<()> {
        self.order(Message::new(
            libc::RTM_DELLINK,
            libc::NLM_F_ACK,
            &link(0, index, None),
        ))
    }

    pub fn addresses(&mut self) -> Result<Vec<Address>> {
        let mut all = self.ask(Message::new(libc::RTM_GETADDR, libc::NLM_F_DUMP, &[0; 8]))?;
        all.retain(|body| body.len() >= 8);
        let read = |body: Vec<u8>| {
            let own = attributes(&body[8..]).find(|(kind, _)| *kind == 2);
            let own = own.and_then(|(_, own)| <[u8; 4]>::try_from(own).ok());
            Address {
                link: number(&body[4..8]),
                own: own.map(Ipv4Addr::from),
                bits: body[1],
                body,
            }
        };
        Ok(all.into_iter().map(read).collect())
    }

    /// A link's first IPv4 address.
    pub fn address(&mut self, index: u32) -> Result<Option<Ipv4Addr>> {
        let all = self.addresses()?;
        let mut own = all.iter().filter(|one| one.link == index);
        Ok(own.find_map(|one| one.own))
    }

    /// The link by which an address is reached.
    pub fn way(&mut self, to: Ipv4Addr) -> Result<Option<u32>> {
        let mut body = [0; 12]; // family, bits of the address, and what else a route has
        body[..2].copy_from_slice(&[2, 32]);
        let question = Message::new(libc::RTM_GETROUTE, libc::NLM_F_ACK, &body);
        let answer = self.ask(question.with(1, &to.octets()))?;
        let mut route = answer.iter().filter_map(|body| body.get(12..));
        let by = route.find_map(|body| attributes(body).find(|(kind, _)| *kind == 4));
        Ok(by.map(|(_, link)| number(link)))
    }

    /// Gives a link an address, with that many bits of it for the network. That
    /// it has it already is no error.
    pub fn add_address(&mut self, index: u32, address: Ipv4Addr, bits: u8) -> Result<()> {
        let mut body = [2, bits, 0, 0, 0, 0, 0, 0]; // family, bits, flags, scope, link
        body[4..].copy_from_slice(&index.to_ne_bytes());
        let flags = libc::NLM_F_ACK | libc::NLM_F_CREATE | libc::NLM_F_EXCL;
        let message = Message::new(libc::RTM_NEWADDR, flags, &body)
            .with(1, &address.octets())
            .with(2, &address.octets());
        match self.order(message) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            done => done,
        }
    }

    pub fn remove_addresses(&mut self, which: impl Fn(&Address) -> bool) -> Result<()> {
        for one in self.addresses()?.iter().filter(|one| which(one)) {
            let mut message = Message::new(libc::RTM_DELADDR, libc::NLM_F_ACK, &one.body[..8]);
            let is = attributes(&one.body[8..]).filter(|(kind, _)| [1, 2].contains(kind));
            for (kind, value) in is {
                message = message.with(kind, value);
            }
            self.order(message)?;
        }
        Ok(())
    }

    /// The IPv4 neighbours whose hardware address has been asked for and is
    /// known.
    pub fn neighbours(&mut self) -> Result<Vec<Neighbour>> {
        let mut body = [0; 12];
        body[0] = 2;
        let all = self.ask(Message::new(libc::RTM_GETNEIGH, libc::NLM_F_DUMP, &body))?;
        let read = |body: &Vec<u8>| {
            // Reachable, stale, delayed or asked again; not the fixed ones.
            if body.get(8)? & 0x1e == 0 {
                return None;
            }
            let (mut address, mut mac) = (None, None);
            for (kind, value) in attributes(body.get(12..)?) {
                match kind {
                    1 => address = <[u8; 4]>::try_from(value).ok(),
                    2 => mac = Mac::try_from(value).ok(),
                    _ => {}
                }
            }
            Some(Neighbour {
                link: number(body.get(4..8)?),
                address: address?.into(),
                mac: mac?,
            })
        };
        Ok(all.iter().filter_map(read).collect())
    }

    /// Forgets a neighbour's hardware address. What is sent to it from now on
    /// waits in the kernel until somebody answers for it. The kernel may have
    /// forgotten it just now: it does so by itself where the last cable of a
    /// bridge is pulled.
    pub fn forget(&mut self, one: &Neighbour) -> Result<()> {
        match self.order(one.message(libc::RTM_DELNEIGH, 0)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            done => done,
        }
    }

    /// Answers for a neighbour: what has waited for it goes out.
    pub fn answer_for(&mut self, one: &Neighbour) -> Result<()> {
        let flags = libc::NLM_F_CREATE | libc::NLM_F_REPLACE;
        self.order(one.message(libc::RTM_NEWNEIGH, flags).with(2, &one.mac))
    }
}

impl Tunnel<'_> {
    /// An old one keeps its port and its MTU.
    fn message(&self, new: bool) -> Message {
        let flags = if new {
            libc::NLM_F_CREATE | libc::NLM_F_EXCL
        } else {
            0
        };
        let body = link(0, 0, Some(true));
        let mut message = Message::new(libc::RTM_NEWLINK, flags | libc::NLM_F_ACK, &body)
            .with(3, format!("{}\0", self.name).as_bytes());
        if let Some(mac) = self.mac {
            message = message.with(1, &mac);
        }
        if let Some((bridge, mtu)) = self.bridge {
            message = message.with(10, &bridge.to_ne_bytes());
            if new {
                message = message.with(4, &mtu.to_ne_bytes());
            }
        }
        message.within(LINKINFO, |info| {
            info.with(1, b"vxlan\0").within(2, |mut data| {
                data = data
                    .with(1, &self.number.to_ne_bytes())
                    .with(4, &self.own.octets());
                if new {
                    data = data.with(15, &TUNNEL_PORT.to_be_bytes());
                }
                if let Some(to) = self.to {
                    data = data.with(2, &to.octets()).with(7, &[0]); // and learns of nobody
                }
                data
            })
        })
    }
}

impl Neighbour {
    fn message(&self, kind: u16, flags: i32) -> Message {
        let mut body = [0; 12]; // family, link, state, flags, type
        body[0] = 2;
        body[4..8].copy_from_slice(&self.link.to_ne_bytes());
        body[8] = 2; // reachable
        Message::new(kind, flags | libc::NLM_F_ACK, &body).with(1, &self.address.octets())
    }
}

/// Speaks to the other ends of a link by hardware addresses alone. No address,
/// no route and no filter that the machine has for its own packets is between
/// them.
pub struct Wire {
    socket: OwnedFd,
    pub link: u32,
}

impl AsRawFd for Wire {
    fn as_raw_fd(&self) -> i32 {
        self.socket.as_raw_fd()
    }
}

impl Wire {
    pub fn open(link: u32) -> Result<Self> {
        // SAFETY: socket has no conditions, and gives a descriptor of our own.
        let socket = unsafe {
            let socket = libc::socket(
                libc::AF_PACKET,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                0, // it hears nothing before it is bound
            );
            if socket < 0 {
                return Err(Error::last_os_error());
            }
            OwnedFd::from_raw_fd(socket)
        };
        let wire = Self { socket, link };
        let (own, length) = wire.end([0; 6]);
        // SAFETY: an address of the length that is said.
        match unsafe { libc::bind(wire.as_raw_fd(), (&raw const own).cast(), length) } {
            0 => Ok(wire),
            _ => Err(Error::last_os_error()),
        }
    }

    /// An address of this link, as the kernel wants it, and its length.
    fn end(&self, mac: Mac) -> (libc::sockaddr_ll, libc::socklen_t) {
        // SAFETY: all zeros is a valid address.
        let mut end: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        end.sll_family = u16::try_from(libc::AF_PACKET).expect("a small number");
        end.sll_protocol = FRAME.to_be();
        end.sll_ifindex = self.link.cast_signed();
        end.sll_halen = 6;
        end.sll_addr[..6].copy_from_slice(&mac);
        let length = libc::socklen_t::try_from(size_of_val(&end)).expect("a small number");
        (end, length)
    }

    pub fn say(&self, to: Mac, what: &[u8]) -> Result<()> {
        let (to, length) = self.end(to);
        // SAFETY: the bytes and the address are as long as is said.
        let sent = unsafe {
            libc::sendto(
                self.as_raw_fd(),
                what.as_ptr().cast(),
                what.len(),
                0,
                (&raw const to).cast(),
                length,
            )
        };
        if sent < 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    /// The next that has been said, and by whom.
    pub fn hear(&self) -> Option<(Vec<u8>, Mac)> {
        let mut buffer = vec![0_u8; 2048];
        let (mut from, mut length) = self.end([0; 6]);
        // SAFETY: there is as much room as is said.
        let got = unsafe {
            libc::recvfrom(
                self.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
                (&raw mut from).cast(),
                &raw mut length,
            )
        };
        buffer.truncate(usize::try_from(got).ok()?);
        Some((buffer, from.sll_addr[..6].try_into().ok()?))
    }
}
