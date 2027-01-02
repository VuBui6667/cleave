//! The far end of the ways by which a copy is reached wherever it is: two small
//! programs on its own network card, inside the machine (`bpf/far.bpf.c`). They
//! move with it. Whoever comes from outside may be led there directly as well.

use std::net::Ipv4Addr;
use std::path;
use std::time::Duration;
use std::{fs, io, mem};

use anyhow::{Context, Result, bail, ensure};
use aya::maps::{Array, HashMap, MapData};
use aya::programs::SchedClassifier;
use aya::programs::tc::{self, NlOptions, TcAttach, TcAttachType, TcError};
use aya::{Ebpf, EbpfLoader, Pod};

use crate::netlink::Netlink;
use crate::pins;
use crate::valve::{self, Flow};

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/far.bpf.o"));

const ENDS: &str = "ENDS";
const CLIENTS: &str = "CLIENTS";
const WAYS: &str = "WAYS";
/// The ways that there are when it begins: a connection and its way in a line.
pub const FILE: &str = "ways";
/// The number that the kernel has for the list of ways, once it is there.
const LIST: &str = "ways-are";
/// And the one for what these programs know, in which they say whether somebody has come.
const HEARD: &str = "heard-is";
/// By then every worker knows where a new machine is. On Virtax that may take two seconds.
const TO_BE_KNOWN: Duration = Duration::from_secs(10);

#[repr(C)]
#[derive(Clone, Copy)]
struct Ends {
    original: [u8; 4],
    own: [u8; 4],
    original_mac: [u8; 6],
    heard: u8,
    pad: u8,
    known: u64,
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Ends {}

impl Ends {
    fn between(original: Ipv4Addr, own: Ipv4Addr) -> Self {
        Self {
            original: original.octets(),
            own: own.octets(),
            original_mac: valve::hardware(original),
            heard: 0,
            pad: 0,
            known: pins::now() + u64::try_from(TO_BE_KNOWN.as_nanos()).unwrap_or_default(),
        }
    }

    fn put(self, ebpf: &mut Ebpf) -> Result<()> {
        let mut ends: Array<_, Self> = ebpf.map_mut(ENDS).context("no map")?.try_into()?;
        Ok(ends.set(0, &self, 0)?)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Client {
    address: [u8; 4],
    port: [u8; 2],
    door: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Client {}

impl From<&Flow> for Client {
    fn from(flow: &Flow) -> Self {
        Self {
            address: flow.peer.ip().octets(),
            port: flow.peer.port().to_be_bytes(),
            door: flow.machine.port().to_be_bytes(),
        }
    }
}

/// How a client is reached.
#[repr(C)]
#[derive(Clone, Copy)]
struct Path {
    way: [u8; 2],
    directly: u8,
    pad: u8,
    more: u32,
    last: u64,
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Path {}

const NEVER: u8 = 0;
const MAY: u8 = 1;
const DOES: u8 = 2;

/// Its name, where it is, and before or after which others: the kernel begins with the lowest, and
/// gives whoever wants none one below 49152.
type Program = (&'static str, TcAttachType, u16);

/// After what a copy is born with.
const LATER: u16 = 50000;
const FAR: [Program; 2] = [
    // What comes is understood before anything is said that asks for it.
    ("far_in", TcAttachType::Ingress, 0),
    ("far_out", TcAttachType::Egress, LATER),
];
/// What a copy is born with.
const HUSH: Program = ("hush", TcAttachType::Egress, 0);
/// The same: what says to whoever asks that it is reached.
const ECHO: Program = ("echo", TcAttachType::Ingress, 0);
/// What it has when it begins to speak by its own address.
const YOUNG: Program = ("young", TcAttachType::Egress, 0);
/// What it has before it goes: its server begins nothing any more.
const LAST: Program = ("last", TcAttachType::Egress, 0);

/// Puts these programs on a card, in the place of the ones that an earlier try
/// has left there. They stay when this process is gone. Nothing holds them but
/// the card: a pin would be in a file system that whoever runs a command in a
/// machine of Virtax's has for himself, and that is gone with the command.
fn attach(mut ebpf: Ebpf, card: u32, programs: &[Program]) -> Result<()> {
    if let Err(error) = tc::qdisc_add_clsact(card)
        && !matches!(&error, TcError::NetlinkError(why) if why.raw_os_error() == Some(libc::EEXIST))
    {
        return Err(error).context("making room for the far end on the card");
    }
    for &(name, at, priority) in programs {
        let program: &mut SchedClassifier =
            ebpf.program_mut(name).context("no program")?.try_into()?;
        program
            .load()
            .with_context(|| format!("the kernel refuses {name}"))?;
        detach(card, (name, at, priority))
            .with_context(|| format!("removing an earlier {name}"))?;
        let options = NlOptions {
            priority,
            ..NlOptions::default()
        };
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

fn detach(card: u32, (name, at, _): Program) -> Result<()> {
    match tc::qdisc_detach_program(card, at.into(), name) {
        Err(TcError::IoError(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => Ok(done?),
    }
}

/// The card that has this address, and not the loopback, which may have it as well.
fn card(address: Ipv4Addr) -> Result<Option<u32>> {
    const LOOPBACK: u32 = 1;
    let addresses = Netlink::open()?.addresses()?;
    let mut its = addresses.iter().filter(|one| one.own == Some(address));
    Ok(its.find(|one| one.link != LOOPBACK).map(|one| one.link))
}

/// From now on this machine speaks by this address only. It has no other one, but a copy
/// that is made of it gets one: so that is silent as soon as it is there, whoever is
/// killed before anybody can see to that.
pub fn hush(original: Ipv4Addr) -> Result<()> {
    let mut ebpf = EbpfLoader::new()
        .load(OBJECT)
        .context("loading what keeps a copy silent")?;
    Ends::between(original, original).put(&mut ebpf)?;
    let card = card(original)?.context("the machine's address is on none of its cards")?;
    attach(ebpf, card, &[HUSH, ECHO])
}

/// And now by any, on the card with this address.
pub fn speak(own: Ipv4Addr) -> Result<()> {
    card(own)?.map_or(Ok(()), |card| {
        detach(card, ECHO)?;
        detach(card, HUSH)
    })
}

/// From now on this machine, a copy, speaks by its own address as well, on the card that has
/// it, and is patient with others who do not know yet where it is.
pub fn speak_first(own: Ipv4Addr) -> Result<()> {
    let mut ebpf = EbpfLoader::new()
        .load(OBJECT)
        .context("loading what keeps a copy patient")?;
    Ends::between(own, own).put(&mut ebpf)?;
    if let Some(card) = card(own)? {
        attach(ebpf, card, &[YOUNG])?;
    }
    speak(own)
}

/// From now on nobody begins anything from this machine, a copy that is about to go.
pub fn begin_no_more(own: Ipv4Addr) -> Result<()> {
    let ebpf = EbpfLoader::new()
        .load(OBJECT)
        .context("loading what has a copy begin nothing")?;
    card(own)?.map_or(Ok(()), |card| attach(ebpf, card, &[LAST]))
}

/// Whether this machine's kernel takes the programs: tried in a network that is
/// gone with this process.
pub fn can() -> Result<()> {
    const LOOPBACK: u32 = 1;
    // SAFETY: unshare has no conditions, and this process has one thread.
    let own = unsafe { libc::unshare(libc::CLONE_NEWNET) };
    ensure!(own == 0, "a new network: {}", io::Error::last_os_error());
    let ebpf = EbpfLoader::new().load(OBJECT)?;
    attach(ebpf, LOOPBACK, &[FAR[0], FAR[1], HUSH, ECHO, YOUNG, LAST])
}

/// Behind a way in the list: he may come directly as well from the first moment on.
pub const DIRECTLY: &str = " directly";

/// From now on this machine, a copy, answers by the ways that it is told of, and
/// learns more by itself. May be done twice, before anybody new comes by one. Gives those who
/// may come directly.
pub fn open(place: &path::Path, original: Ipv4Addr, own: Ipv4Addr) -> Result<Vec<Flow>> {
    let mut ebpf = EbpfLoader::new()
        .load(OBJECT)
        .context("loading the far end")?;
    Ends::between(original, own).put(&mut ebpf)?;
    let aya::maps::Map::Array(data) = ebpf.map(ENDS).context("no map")? else {
        bail!("the ends are something else");
    };
    let heard = data.info()?.id();

    let (mut all, mut direct) = (vec![], vec![]);
    for line in fs::read_to_string(place.join(FILE))?.lines() {
        let known = line.strip_suffix(DIRECTLY);
        let (flow, way) = known
            .unwrap_or(line)
            .split_once(' ')
            .context("a way is a flow and a port")?;
        let (flow, way): (Flow, u16) = (flow.parse()?, way.parse()?);
        let directly = if known.is_some() { MAY } else { NEVER };
        all.push((Client::from(&flow), way.to_be_bytes(), directly));
        direct.extend(known.map(|_| flow));
    }
    let mut clients: HashMap<_, [u8; 2], Client> =
        ebpf.map_mut(CLIENTS).context("no map")?.try_into()?;
    for (client, way, _) in &all {
        clients.insert(way, client, 0)?;
    }
    let list = ebpf.map_mut(WAYS).context("no map")?;
    let aya::maps::Map::HashMap(data) = &*list else {
        bail!("the ways are something else");
    };
    let number = data.info()?.id();
    let mut ways: HashMap<_, Client, Path> = list.try_into()?;
    for (client, way, directly) in &all {
        let path = Path {
            way: *way,
            directly: *directly,
            pad: 0,
            more: 0,
            last: 0,
        };
        ways.insert(client, &path, 0)?;
    }

    let card = card(own)?.context("the copy has lost its address")?;
    attach(ebpf, card, &FAR)?;
    detach(card, YOUNG)?;
    fs::write(place.join(HEARD), heard.to_string())?;
    fs::write(place.join(LIST), number.to_string())?;
    Ok(direct)
}

/// Whether somebody has come to this copy since its ways were opened from this place.
pub struct Heard(Array<MapData, Ends>);

impl Heard {
    pub fn at(place: &path::Path) -> Result<Self> {
        let number = fs::read_to_string(place.join(HEARD)).context("no way leads here")?;
        let data = MapData::from_id(number.parse()?).context("the ways are gone")?;
        Ok(Self(Array::try_from(aya::maps::Map::Array(data))?))
    }

    pub fn is_there(&self) -> Result<bool> {
        Ok(self.0.get(&0, 0)?.heard != 0)
    }
}

/// The ways of a copy, for as long as it runs.
pub struct Ways(HashMap<MapData, Client, Path>);

impl Ways {
    pub fn of(place: &path::Path) -> Result<Self> {
        let number = fs::read_to_string(place.join(LIST)).context("no way leads here")?;
        let data = MapData::from_id(number.parse()?).context("the ways are gone")?;
        Ok(Self(HashMap::try_from(aya::maps::Map::HashMap(data))?))
    }

    /// From now on he may come directly as well, if there is a way for him.
    pub fn may_be_direct(&mut self, flow: &Flow) -> Result<()> {
        let client = Client::from(flow);
        if let Ok(path) = self.0.get(&client, 0)
            && path.directly == NEVER
        {
            let path = Path {
                directly: MAY,
                ..path
            };
            self.0.insert(&client, &path, 0)?;
        }
        Ok(())
    }

    /// Whether he may come directly: only somebody whom the copy has been given
    /// may.
    pub fn may_come(&self, flow: &Flow) -> bool {
        let path = self.0.get(&Client::from(flow), 0);
        path.is_ok_and(|path| path.directly != NEVER)
    }

    /// Whether the last that he has said came directly.
    pub fn is_direct(&self, flow: &Flow) -> bool {
        let path = self.0.get(&Client::from(flow), 0);
        path.is_ok_and(|path| path.directly == DOES)
    }
}
