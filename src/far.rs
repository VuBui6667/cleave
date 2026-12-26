//! The far end of the ways by which a copy is reached wherever it is: two small
//! programs on its own network card, inside the machine (`bpf/far.bpf.c`). They
//! move with it.

use std::net::Ipv4Addr;
use std::path::Path;
use std::{fs, io, mem};

use anyhow::{Context, Result, ensure};
use aya::maps::{Array, HashMap};
use aya::programs::SchedClassifier;
use aya::programs::tc::{self, NlOptions, TcAttach, TcAttachType, TcError};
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

const PROGRAMS: [(&str, TcAttachType); 2] = [
    // What comes is understood before anything is said that asks for it.
    ("far_in", TcAttachType::Ingress),
    ("far_out", TcAttachType::Egress),
];

/// Puts both programs on a card, in the place of the ones that an earlier try
/// has left there. They stay when this process is gone. Nothing holds them but
/// the card: a pin would be in a file system that whoever runs a command in a
/// machine of Virtax's has for himself, and that is gone with the command.
fn attach(mut ebpf: Ebpf, card: u32) -> Result<()> {
    if let Err(error) = tc::qdisc_add_clsact(card)
        && !matches!(&error, TcError::NetlinkError(why) if why.raw_os_error() == Some(libc::EEXIST))
    {
        return Err(error).context("making room for the far end on the card");
    }
    for (name, at) in PROGRAMS {
        let program: &mut SchedClassifier =
            ebpf.program_mut(name).context("no program")?.try_into()?;
        program
            .load()
            .with_context(|| format!("the kernel refuses {name}"))?;
        match tc::qdisc_detach_program(card, at.into(), name) {
            Err(TcError::IoError(error)) if error.kind() == io::ErrorKind::NotFound => {}
            done => done.with_context(|| format!("removing an earlier {name}"))?,
        }
        let options = NlOptions::default();
        let to = TcAttach::Netlink {
            parent: at.into(),
            options,
        };
        program
            .attach(card, to)
            .with_context(|| format!("attaching {name}"))?;
    }
    mem::forget(ebpf);
    Ok(())
}

/// Whether this machine's kernel takes the programs: tried in a network that is
/// gone with this process.
pub fn can() -> Result<()> {
    const LOOPBACK: u32 = 1;
    // SAFETY: unshare has no conditions, and this process has one thread.
    let own = unsafe { libc::unshare(libc::CLONE_NEWNET) };
    ensure!(own == 0, "a new network: {}", io::Error::last_os_error());
    attach(EbpfLoader::new().load(OBJECT)?, LOOPBACK)
}

/// From now on this machine, a copy, answers by the ways that it is told of, and
/// learns more by itself. May be done twice, before anybody new comes by one.
pub fn open(place: &Path, original: Ipv4Addr, own: Ipv4Addr) -> Result<()> {
    let mut ebpf = EbpfLoader::new()
        .load(OBJECT)
        .context("loading the far end")?;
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
    attach(ebpf, card)
}
