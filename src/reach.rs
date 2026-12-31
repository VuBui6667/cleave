//! Whether a copy on another worker is reached from here, as those are to reach it whom it is
//! given: something is said to it that is answered there, by the way that all of them take,
//! before anything is decided. A worker does not know at once where a new machine is, and
//! the way between the two may be broken.
//!
//! It goes out at the original's tap with a mark, and the valve there turns it round, as if
//! the original had said it. What the copy was born with answers (`echo` in `bpf/far.bpf.c`),
//! and that comes to the original, whose kernel has not asked and says nothing.

use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};
use std::{io, mem, process};

use anyhow::{Context, Result, bail};

use crate::{pins, valve};

/// The valve knows it by this.
const PROBE: u32 = 0xc1ea_7e02;
const ETHERNET: usize = 14;
const HEADER: usize = 20;
/// An echo, and what is in it.
const ECHO: usize = 16;
const ALL: usize = ETHERNET + HEADER + ECHO;
const AGAIN: Duration = Duration::from_millis(10);

/// The sum over a header, as the internet protocols want it.
fn sum(bytes: &[u8]) -> [u8; 2] {
    let words = bytes.chunks(2);
    let words = words.map(|two| u32::from(two[0]) << 8 | u32::from(*two.get(1).unwrap_or(&0)));
    let mut all: u32 = words.sum();
    while all > 0xffff {
        all = (all & 0xffff) + (all >> 16);
    }
    (!u16::try_from(all).expect("it fits")).to_be_bytes()
}

fn asks(from: Ipv4Addr, to: Ipv4Addr, id: u16, number: u16) -> [u8; ALL] {
    let mut frame = [0; ALL];
    frame[..6].copy_from_slice(&valve::hardware(to));
    frame[6..12].copy_from_slice(&valve::hardware(from));
    frame[12..14].copy_from_slice(&[0x08, 0x00]);
    let (ip, echo) = frame[ETHERNET..].split_at_mut(HEADER);
    let long = u16::try_from(HEADER + ECHO).expect("it is short");
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&long.to_be_bytes());
    (ip[8], ip[9]) = (64, 1);
    ip[12..16].copy_from_slice(&from.octets());
    ip[16..20].copy_from_slice(&to.octets());
    let check = sum(ip);
    ip[10..12].copy_from_slice(&check);
    echo[0] = 8;
    echo[4..6].copy_from_slice(&id.to_be_bytes());
    echo[6..8].copy_from_slice(&number.to_be_bytes());
    let check = sum(echo);
    echo[2..4].copy_from_slice(&check);
    frame
}

/// Whether this is the answer to one of those.
fn answers(frame: &[u8], from: Ipv4Addr, to: Ipv4Addr, id: u16) -> bool {
    frame.len() >= ETHERNET + HEADER + 8
        && frame[12..15] == [0x08, 0x00, 0x45]
        && frame[ETHERNET + 9] == 1
        && frame[ETHERNET + 12..ETHERNET + 16] == from.octets()
        && frame[ETHERNET + 16..ETHERNET + 20] == to.octets()
        && frame[ETHERNET + HEADER] == 0
        && frame[ETHERNET + HEADER + 4..ETHERNET + HEADER + 6] == id.to_be_bytes()
}

fn done(what: libc::c_int) -> io::Result<libc::c_int> {
    match what {
        -1 => Err(io::Error::last_os_error()),
        what => Ok(what),
    }
}

fn long<T>() -> libc::socklen_t {
    libc::socklen_t::try_from(mem::size_of::<T>()).expect("it is short")
}

/// What says something at this tap with the mark, and hears what goes by there in both directions,
/// of these protocols.
fn at(tap: u32, protocol: libc::c_int) -> io::Result<OwnedFd> {
    let all = u16::try_from(protocol).expect("it is small").to_be();
    // SAFETY: socket has no conditions, and what it gives is nobody else's.
    let socket = unsafe {
        let kind = libc::SOCK_RAW | libc::SOCK_CLOEXEC;
        OwnedFd::from_raw_fd(done(libc::socket(libc::AF_PACKET, kind, all.into()))?)
    };
    // SAFETY: all of it may be zero.
    let mut place: libc::sockaddr_ll = unsafe { mem::zeroed() };
    place.sll_family = u16::try_from(libc::AF_PACKET).expect("it is small");
    place.sll_protocol = all;
    place.sll_ifindex = i32::try_from(tap).expect("it is small");
    // SAFETY: the address is as long as it says, and there until the call is over.
    done(unsafe {
        libc::bind(
            socket.as_raw_fd(),
            (&raw const place).cast(),
            long::<libc::sockaddr_ll>(),
        )
    })?;
    let mark = PROBE;
    // SAFETY: the same is true of the mark.
    done(unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_MARK,
            (&raw const mark).cast(),
            long::<u32>(),
        )
    })?;
    Ok(socket)
}

/// Waits until the copy answers what comes to it from here as if the original had said it, for as
/// long as anybody wants to know.
pub fn is_reached(
    tap: &str,
    original: Ipv4Addr,
    copy: Ipv4Addr,
    is_asked: impl Fn() -> bool,
) -> Result<()> {
    // Where both workers are one kernel, as in the tests, whoever has said something does not
    // hear what is made of the same frame.
    let tap = pins::index(tap)?;
    let says = at(tap, 0).context("speaking at the original's tap")?;
    let hears = at(tap, libc::ETH_P_ALL).context("listening at the original's tap")?;
    let id = u16::try_from(process::id() & 0xffff).expect("it is masked");
    let mut number = 0;
    let mut heard = [0; 128];
    while is_asked() {
        // Each is a connection of its own for whoever leads it astray and remembers that.
        let frame = asks(original, copy, id ^ number, number);
        // SAFETY: the frame is as long as it says. If it is not sent another one is.
        unsafe { libc::send(says.as_raw_fd(), frame.as_ptr().cast(), frame.len(), 0) };
        let next = Instant::now() + AGAIN;
        loop {
            let left = next.saturating_duration_since(Instant::now());
            let mut one = libc::pollfd {
                fd: hears.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let left = i32::try_from(left.as_millis()).expect("it is short");
            // SAFETY: it is one, and there until the call is over.
            if left == 0 || unsafe { libc::poll(&raw mut one, 1, left) } < 1 {
                break;
            }
            // SAFETY: there is room for so much.
            let many = unsafe {
                libc::recv(
                    hears.as_raw_fd(),
                    heard.as_mut_ptr().cast(),
                    heard.len(),
                    libc::MSG_DONTWAIT,
                )
            };
            let Ok(many) = usize::try_from(many) else {
                break;
            };
            let frame = &heard[..many];
            if (0..=number).any(|before| answers(frame, copy, original, id ^ before)) {
                return Ok(());
            }
        }
        number = number.wrapping_add(1);
    }
    bail!("nothing comes back from there")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_its_answer() {
        let [original, copy] = ["10.9.0.2", "10.9.0.3"].map(|one| one.parse().unwrap());
        let asked = asks(original, copy, 7, 1);
        assert_eq!(sum(&asked[ETHERNET..ETHERNET + HEADER]), [0, 0]);
        assert_eq!(sum(&asked[ETHERNET + HEADER..]), [0, 0]);
        assert!(!answers(&asked, original, copy, 7), "it is no answer");
        let mut answer = asks(copy, original, 7, 1);
        answer[ETHERNET + HEADER] = 0;
        assert!(answers(&answer, copy, original, 7));
        assert!(
            !answers(&answer, copy, original, 8),
            "somebody else has asked"
        );
    }
}
