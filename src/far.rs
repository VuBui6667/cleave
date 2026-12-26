//! The far end of the ways by which a copy is reached wherever it is: two small
//! programs on its own network card, inside the machine (`bpf/far.bpf.c`). They
//! move with it.

use std::ffi::CString;
use std::fs;
use std::net::Ipv4Addr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use aya::maps::{Array, HashMap};
use aya::programs::SchedClassifier;
use aya::programs::tc::TcAttachType;
use aya::{Ebpf, EbpfLoader, Pod};

use crate::netlink::Netlink;
use crate::valve::{self, Flow};

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/far.bpf.o"));

const ENDS: &str = "ENDS";
const CLIENTS: &str = "CLIENTS";
const WAYS: &str = "WAYS";
/// The ways that there are when it begins: a connection and its way in a line.
pub const FILE: &str = "ways";

#[repr(C)]
#[derive(Clone, Copy)]
struct Ends {
    original: [u8; 4],
    own: [u8; 4],
    original_mac: [u8; 6],
    pad: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Ends {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Client {
    address: [u8; 4],
    port: [u8; 2],
    door: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Client {}

/// Whether this machine's kernel takes the programs.
pub fn can() -> Result<()> {
    let mut ebpf = EbpfLoader::new().load(OBJECT)?;
    for name in ["far_in", "far_out"] {
        let program: &mut SchedClassifier =
            ebpf.program_mut(name).context("no program")?.try_into()?;
        program.load().with_context(|| format!("loading {name}"))?;
    }
    Ok(())
}

fn load(pins: &Path) -> Result<Ebpf> {
    let mut loader = EbpfLoader::new();
    for map in [ENDS, CLIENTS, WAYS] {
        loader.map_pin_path(map, pins.join(map));
    }
    Ok(loader.load(OBJECT)?)
}

/// From now on this machine, a copy, answers by the ways that it is told of, and
/// learns more by itself. May be done twice.
pub fn open(place: &Path, original: Ipv4Addr, own: Ipv4Addr) -> Result<()> {
    let pins = place.join("bpf");
    fs::create_dir_all(&pins)?;
    if !pins.join(ENDS).exists() {
        let at = CString::new(pins.as_os_str().as_bytes())?;
        // SAFETY: three strings that end, and no data.
        let done = unsafe {
            libc::mount(
                c"none".as_ptr(),
                at.as_ptr(),
                c"bpf".as_ptr(),
                0,
                std::ptr::null(),
            )
        };
        ensure!(
            done == 0,
            "mounting {}: {}",
            pins.display(),
            std::io::Error::last_os_error()
        );
    }
    let mut ebpf = load(&pins).context("loading the far end")?;
    let mut ends: Array<_, Ends> = ebpf.map_mut(ENDS).context("no map")?.try_into()?;
    let between = Ends {
        original: original.octets(),
        own: own.octets(),
        original_mac: valve::hardware(original),
        pad: [0; 2],
    };
    ends.set(0, &between, 0)?;

    let mut all = vec![];
    for line in fs::read_to_string(place.join(FILE))?.lines() {
        let (flow, way) = line.split_once(' ').context("a way is a flow and a port")?;
        let (flow, way): (Flow, u16) = (flow.parse()?, way.parse()?);
        let client = Client {
            address: flow.peer.ip().octets(),
            port: flow.peer.port().to_be_bytes(),
            door: flow.machine.port().to_be_bytes(),
        };
        all.push((client, way.to_be_bytes()));
    }
    let mut clients: HashMap<_, [u8; 2], Client> =
        ebpf.map_mut(CLIENTS).context("no map")?.try_into()?;
    for (client, way) in &all {
        clients.insert(way, client, 0)?;
    }
    let mut ways: HashMap<_, Client, [u8; 2]> = ebpf.map_mut(WAYS).context("no map")?.try_into()?;
    for (client, way) in &all {
        ways.insert(client, way, 0)?;
    }

    let mut here = Netlink::open()?;
    let addresses = here.addresses()?;
    let card = addresses.iter().find(|one| one.own == Some(own));
    let card = card.context("the copy has lost its address")?.link;
    let links = here.links()?;
    let card = links.iter().find(|one| one.index == card);
    let card = &card.context("its card is gone")?.name;
    // What comes is understood before anything is said that asks for it.
    valve::attach(&mut ebpf, &pins, "far_in", card, TcAttachType::Ingress)?;
    valve::attach(&mut ebpf, &pins, "far_out", card, TcAttachType::Egress)
}
