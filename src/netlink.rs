//! The kernel's networking, by the few messages that a machine or its copy needs.

use std::io::{Error, ErrorKind, Result};
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// The table of ways that is asked if no rule says otherwise.
const MAIN: u8 = 254;

pub struct Link {
    pub index: u32,
    pub name: String,
}

/// An address of a link.
pub struct Address {
    pub link: u32,
    /// Nothing for one of IPv6.
    pub own: Option<Ipv4Addr>,
    body: Vec<u8>,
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
        let all = Message::new(libc::RTM_GETLINK, libc::NLM_F_DUMP, &[0; 16]);
        let read = |body: &Vec<u8>| {
            let mut link = Link {
                index: number(body.get(4..8)?),
                name: String::new(),
            };
            let name = attributes(body.get(16..)?).find(|(kind, _)| *kind == 3);
            if let Some((_, name)) = name {
                link.name = String::from_utf8_lossy(name).trim_end_matches('\0').into();
            }
            Some(link)
        };
        Ok(self.ask(all)?.iter().filter_map(read).collect())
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
                body,
            }
        };
        Ok(all.into_iter().map(read).collect())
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

    /// The way to everybody by this link, for when there is no other, or that way no more.
    fn last_way(&mut self, kind: u16, flags: i32, index: u32) -> Result<()> {
        // family, bits, bits, tos, table, by whom, how far, kind, flags
        let mut body = [2, 0, 0, 0, MAIN, 4, 253, 1, 0, 0, 0, 0];
        if kind == libc::RTM_DELROUTE {
            (body[5], body[6]) = (0, 255); // whoever has made it, and however far
        }
        let message = Message::new(kind, libc::NLM_F_ACK | flags, &body)
            .with(libc::RTA_OIF, &index.to_ne_bytes())
            .with(libc::RTA_PRIORITY, &u32::MAX.to_ne_bytes());
        self.order(message)
    }

    /// That it has it already is no error.
    pub fn add_last_way(&mut self, index: u32) -> Result<()> {
        let flags = libc::NLM_F_CREATE | libc::NLM_F_EXCL;
        match self.last_way(libc::RTM_NEWROUTE, flags, index) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            done => done,
        }
    }

    /// Nor that it has none.
    pub fn remove_last_way(&mut self, index: u32) -> Result<()> {
        match self.last_way(libc::RTM_DELROUTE, 0, index) {
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => Ok(()),
            done => done,
        }
    }

    /// Whether there is a way to everybody by another link than this one.
    pub fn has_way_beside(&mut self, index: u32) -> Result<bool> {
        let mut body = [0; 12];
        body[0] = 2;
        let all = self.ask(Message::new(libc::RTM_GETROUTE, libc::NLM_F_DUMP, &body))?;
        // To any address, in the main table, and not one that says that there is none.
        let is_way =
            |body: &&Vec<u8>| body.len() >= 12 && [body[1], body[4], body[7]] == [0, MAIN, 1];
        Ok(all.iter().filter(is_way).any(|body| {
            let by = attributes(&body[12..]).find(|(kind, _)| *kind == libc::RTA_OIF);
            by.is_some_and(|(_, by)| number(by) != index)
        }))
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
}
