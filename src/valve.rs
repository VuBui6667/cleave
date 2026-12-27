//! The worker's side of the valve: its programs on the taps, and its maps,
//! which hold who owns a connection. Everything is pinned, so a connection
//! keeps its owner when this program ends or is killed.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use aya::maps::{HashMap, MapData};
use aya::programs::SchedClassifier;
use aya::programs::links::{FdLink, LinkOrder};
use aya::programs::tc::{TcAttach, TcAttachType};
use aya::{Ebpf, EbpfLoader, Pod};
use serde::{Deserialize, Serialize};

pub mod ways;

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/valve.bpf.o"));

const PINS: &str = "/sys/fs/bpf/cleave";
const FLOWS: &str = "FLOWS";
const CUTS: &str = "CUTS";
const SEEN: &str = "SEEN";
const SHARES: &str = "SHARES";
const OWN: &str = "OWN";
const HOMES: &str = "HOMES";

/// A connection, from the machine's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Flow {
    pub machine: SocketAddrV4,
    pub peer: SocketAddrV4,
}

impl FromStr for Flow {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (machine, peer) = text
            .split_once('=')
            .context("a connection is machine:port=peer:port")?;
        Ok(Self {
            machine: machine.parse()?,
            peer: peer.parse()?,
        })
    }
}

impl fmt::Display for Flow {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}={}", self.machine, self.peer)
    }
}

/// Who speaks on the connections of a cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Owner {
    Original = 0,
    Nobody = 1,
    Copy = 2,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FlowKey {
    machine: [u8; 4],
    peer: [u8; 4],
    machine_port: [u8; 2],
    peer_port: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for FlowKey {}

impl From<Flow> for FlowKey {
    fn from(flow: Flow) -> Self {
        Self {
            machine: flow.machine.ip().octets(),
            peer: flow.peer.ip().octets(),
            machine_port: flow.machine.port().to_be_bytes(),
            peer_port: flow.peer.port().to_be_bytes(),
        }
    }
}

impl From<FlowKey> for Flow {
    fn from(key: FlowKey) -> Self {
        let end = |address: [u8; 4], port: [u8; 2]| {
            SocketAddrV4::new(Ipv4Addr::from(address), u16::from_be_bytes(port))
        };
        Self {
            machine: end(key.machine, key.machine_port),
            peer: end(key.peer, key.peer_port),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CutValue {
    owner: u32,
    original_tap: u32,
    copy_tap: u32,
    original_mac: [u8; 6],
    copy_mac: [u8; 6],
    copy_address: [u8; 4],
    how: u32,
}

// SAFETY: plain integers, 32 bytes without padding.
unsafe impl Pod for CutValue {}

/// Who has a connection, and how far it is.
#[repr(C)]
#[derive(Clone, Copy)]
struct Has {
    cut: u32,
    begun: u32,
    over: u32,
    said: u32,
    served: u8,
    young: u8,
    hop: [u8; 6],
    last: u64,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Has {}

impl Has {
    fn by(cut: u32) -> Self {
        Self {
            cut,
            begun: 0,
            over: 0,
            said: 0,
            served: 0,
            young: 0,
            hop: [0; 6],
            last: 0,
        }
    }

    /// Both ends have said that nothing more comes, or the copy has broken off. If
    /// it only looks as if the client had, the copy has to be asked.
    fn is_over(&self) -> bool {
        self.over & 3 == 3
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Door {
    machine: [u8; 4],
    port: [u8; 2],
    pad: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Door {}

const COPIES: usize = 7;
/// Whether what is written into a map may be there already.
const BPF_ANY: u64 = 0;
const BPF_NOEXIST: u64 = 1;

/// The cuts whose copies get their share of the new connections.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Share {
    /// One of the cuts for which all that come from one address go to the same.
    together: u32,
    copies: u32,
    cuts: [u32; COPIES],
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Share {}

impl Share {
    fn cuts(&self) -> &[u32] {
        &self.cuts[..COPIES.min(self.copies as usize)]
    }

    fn with(self, cuts: &[u32]) -> Self {
        let mut share = Self {
            together: self.together,
            copies: u32::try_from(cuts.len()).expect("a handful"),
            ..Self::default()
        };
        share.cuts[..cuts.len()].copy_from_slice(cuts);
        share
    }
}

/// Somebody whose connections stay together.
#[repr(C)]
#[derive(Clone, Copy)]
struct Home {
    machine: [u8; 4],
    peer: [u8; 4],
    port: [u8; 2],
    pad: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Home {}

/// The ports of a machine by which those come who are divided.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Doors {
    /// The machine's address.
    pub address: Ipv4Addr,
    pub ports: Vec<u16>,
    /// All connections from one address stay together.
    #[serde(default)]
    pub together: bool,
}

impl Doors {
    fn all(&self) -> impl Iterator<Item = Door> {
        self.ports.iter().map(|port| Door {
            machine: self.address.octets(),
            port: port.to_be_bytes(),
            pad: [0; 2],
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SeenKey {
    place: u32,
    what: u32,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for SeenKey {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Seen {
    frames: u64,
    bytes: u64,
    first: u64,
    last: u64,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Seen {}

const WHAT: [&str; 8] = [
    "the original said",
    "the original heard",
    "said while held, dropped",
    "heard while held, dropped",
    "the original said too late, dropped",
    "the copy said",
    "the copy heard",
    "the copy said behind the fence, dropped",
];

/// The hardware address Virtax gives the net device with this address.
pub fn hardware(address: Ipv4Addr) -> [u8; 6] {
    let [a, b, c, d] = address.octets();
    [0x02, 0x00, a, b, c, d]
}

/// The name of a machine's tap on its worker.
pub fn tap_name(prefix: &str, machine: &str, net: &str) -> String {
    // FNV-1a, as Virtax names them.
    let hash = format!("{machine}/{net}")
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    let mut name = format!("{prefix}{hash:08x}");
    name.truncate(15); // the kernel's limit, which Virtax cuts at too
    name
}

fn device(tap: &str) -> PathBuf {
    Path::new("/sys/class/net").join(tap)
}

/// Whether this is the worker that has the tap.
pub fn is_here(tap: &str) -> bool {
    device(tap).exists()
}

fn number(tap: &str, file: &str) -> Result<u64> {
    let path = device(tap).join(file);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text.trim().parse()?)
}

fn index(tap: &str) -> Result<u32> {
    Ok(u32::try_from(number(tap, "ifindex")?)?)
}

/// Whoever has this is the only one to pin something, or to say to whom a
/// connection belongs: there may be more commands at a time.
fn turn() -> Result<File> {
    fs::create_dir_all(PINS).with_context(|| format!("making {PINS}"))?;
    let turn = File::open(PINS)?;
    turn.lock()?;
    Ok(turn)
}

/// Loads the programs with the maps that are already pinned, or pins new ones.
fn load(_turn: &File) -> Result<Ebpf> {
    let pins = Path::new(PINS);
    let mut loader = EbpfLoader::new();
    for map in [
        FLOWS,
        CUTS,
        SEEN,
        SHARES,
        HOMES,
        OWN,
        ways::WAYS,
        ways::FARS,
    ] {
        loader.map_pin_path(map, pins.join(map));
    }
    loader.load(OBJECT).with_context(|| {
        format!("loading the valve (where another version was before: remove {PINS} once nothing is open)")
    })
}

/// Puts a program on a device, ahead of all others, for as long as its pin is
/// there.
fn attach(
    ebpf: &mut Ebpf,
    pins: &Path,
    program: &str,
    tap: &str,
    kind: TcAttachType,
) -> Result<()> {
    let classifier: &mut SchedClassifier = ebpf
        .program_mut(program)
        .with_context(|| format!("no program {program}"))?
        .try_into()?;
    classifier
        .load()
        .with_context(|| format!("the kernel refuses {program}"))?;
    let id = classifier
        .attach(
            index(tap)?,
            TcAttach::Tcx {
                attach_type: kind,
                order: LinkOrder::first(),
            },
        )
        .with_context(|| format!("attaching {program} to {tap}"))?;
    let link = FdLink::try_from(classifier.take_link(id)?)?;
    let pin = pins.join(format!("{tap}-{program}"));
    match fs::remove_file(&pin) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    link.pin(&pin)
        .with_context(|| format!("pinning {}", pin.display()))?;
    Ok(())
}

/// Puts the valve on the tap of a machine whose connections may leave. Open
/// until a connection is held.
pub fn guard_original(tap: &str) -> Result<()> {
    let turn = turn()?;
    let mut ebpf = load(&turn)?;
    let pins = Path::new(PINS);
    attach(&mut ebpf, pins, "original_out", tap, TcAttachType::Ingress)?;
    attach(&mut ebpf, pins, "original_in", tap, TcAttachType::Egress)
}

/// What the fence found when it went up.
pub struct Fence {
    /// How long the tap was waited for.
    pub waited: Duration,
    /// Frames the copy had sent by then. Not zero: the fence was late, and the
    /// copy has to go.
    pub before: u64,
    /// The tap it is on.
    pub index: u32,
}

/// Puts a copy behind the fence as soon as its tap is there.
pub fn fence(tap: &str, patience: Duration) -> Result<Fence> {
    let mut ebpf = load(&turn()?)?;
    let program: &mut SchedClassifier = ebpf
        .program_mut("copy_out")
        .context("no program copy_out")?
        .try_into()?;
    program.load().context("the kernel refuses copy_out")?;
    let start = Instant::now();
    // The kernel makes a device's directory before the files in it, so the
    // tap is there once its number can be read.
    let index = loop {
        match index(tap) {
            Ok(index) if number(tap, "statistics/rx_packets").is_ok() => break index,
            _ if start.elapsed() > patience => bail!("no tap {tap} after {patience:?}"),
            _ => thread::sleep(Duration::from_micros(200)),
        }
    };
    let waited = start.elapsed();
    let id = program
        .attach(
            index,
            TcAttach::Tcx {
                attach_type: TcAttachType::Ingress,
                order: LinkOrder::first(),
            },
        )
        .with_context(|| format!("attaching copy_out to {tap}"))?;
    let before = number(tap, "statistics/rx_packets")?;
    let link = FdLink::try_from(program.take_link(id)?)?;
    let pin = Path::new(PINS).join(format!("{tap}-copy_out"));
    let _ = fs::remove_file(&pin);
    link.pin(&pin)
        .with_context(|| format!("pinning {}", pin.display()))?;
    Ok(Fence {
        waited,
        before,
        index,
    })
}

fn table<K: Pod, V: Pod>(name: &str) -> Result<HashMap<MapData, K, V>> {
    let pin = Path::new(PINS).join(name);
    let data = MapData::from_pin(&pin).with_context(|| format!("opening {}", pin.display()))?;
    Ok(HashMap::try_from(aya::maps::Map::HashMap(data))?)
}

/// Who owns the connections of a cut, if the cut is there.
pub fn owner(cut: u32) -> Option<Owner> {
    let value = table::<u32, CutValue>(CUTS).ok()?.get(&cut, 0).ok()?;
    Some(match value.owner {
        0 => Owner::Original,
        1 => Owner::Nobody,
        _ => Owner::Copy,
    })
}

/// Unpins the programs of taps that are gone.
pub fn sweep() {
    for entry in fs::read_dir(PINS).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if let Some((tap, _)) = name.to_string_lossy().rsplit_once('-')
            && !device(tap).exists()
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Holds connections: from now on nobody speaks on them.
pub fn hold(cut: u32, tap: &str, flows: &[Flow]) -> Result<()> {
    let Some(first) = flows.first() else {
        bail!("no connection to hold");
    };
    let _turn = turn()?;
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    if cuts.get(&cut, 0).is_ok() {
        bail!("there is a cut {cut} already");
    }
    // Open first, then every connection, then shut all of them with one write.
    let mut value = CutValue {
        owner: Owner::Original as u32,
        original_tap: index(tap)?,
        copy_tap: 0,
        original_mac: hardware(*first.machine.ip()),
        copy_mac: [0; 6],
        copy_address: [0; 4],
        how: 0,
    };
    cuts.insert(&cut, &value, 0)?;
    let mut table = table::<FlowKey, Has>(FLOWS)?;
    for flow in flows {
        if let Ok(Has { cut: other, .. }) = table.get(&FlowKey::from(*flow), 0) {
            cuts.remove(&cut)?;
            bail!("{flow} belongs to cut {other} already");
        }
    }
    for flow in flows {
        table.insert(&FlowKey::from(*flow), &Has::by(cut), 0)?;
    }
    value.owner = Owner::Nobody as u32;
    cuts.insert(&cut, &value, 0)?;
    Ok(())
}

/// Holds more connections with those that a cut holds.
pub fn hold_more(cut: u32, flows: &[Flow]) -> Result<()> {
    let _turn = turn()?;
    ensure!(owner(cut) == Some(Owner::Nobody), "nothing is held");
    let mut table = table::<FlowKey, Has>(FLOWS)?;
    for flow in flows {
        table.insert(&FlowKey::from(*flow), &Has::by(cut), 0)?;
    }
    Ok(())
}

/// The decision, one write: the held connections belong to the copy.
///
/// `fenced` is the tap the fence went up on, if the caller knows: a tap of the
/// same name made since would stand open.
pub fn give(cut: u32, tap: &str, fenced: Option<u32>, copy: Ipv4Addr) -> Result<()> {
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    let mut value = cuts
        .get(&cut, 0)
        .with_context(|| format!("there is no cut {cut}"))?;
    if value.owner != Owner::Nobody as u32 {
        bail!("the connections of cut {cut} are not held");
    }
    let copy_tap = index(tap)?;
    if fenced.is_some_and(|fenced| fenced != copy_tap) {
        bail!("{tap} is another device than the one the fence is on");
    }
    value.owner = Owner::Copy as u32;
    value.copy_tap = copy_tap;
    value.copy_mac = hardware(copy);
    value.copy_address = copy.octets();
    cuts.insert(&cut, &value, 0)?;
    Ok(())
}

/// The other decision: nothing has happened.
pub fn home(cut: u32) -> Result<()> {
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    let mut value = cuts
        .get(&cut, 0)
        .with_context(|| format!("there is no cut {cut}"))?;
    if value.owner != Owner::Nobody as u32 {
        bail!("the connections of cut {cut} are not held");
    }
    value.owner = Owner::Original as u32;
    cuts.insert(&cut, &value, 0)?;
    Ok(())
}

/// The connections of a cut, less those by whose port the client has begun
/// another one: of these nothing comes by any more.
pub fn flows(cut: u32) -> Result<Vec<Flow>> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    Ok(all
        .filter(|(_, has)| has.cut == cut)
        .map(|(flow, _)| Flow::from(flow))
        .collect())
}

/// Those of a cut that are not over, each with the number that it has begun with:
/// by it one is told from the next of the same client by the same port.
pub fn open(cut: u32) -> Result<BTreeSet<(Flow, u32)>> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    Ok(all
        .filter(|(_, has)| has.cut == cut && !has.is_over())
        .map(|(flow, has)| (Flow::from(flow), has.begun))
        .collect())
}

/// These connections of a cut are its copy's no more. Whoever says something on
/// one hears from the original that there is none.
pub fn lose<'a>(which: impl IntoIterator<Item = &'a Flow> + Clone) -> Result<()> {
    let mut flows = table::<FlowKey, Has>(FLOWS)?;
    for flow in which.clone() {
        let flow = FlowKey::from(*flow);
        // The client may have begun another one just now.
        if let Err(error) = flows.remove(&flow)
            && flows.get(&flow, 0).is_ok()
        {
            return Err(error.into());
        }
    }
    ways::leave(which);
    Ok(())
}

/// Whether the copy has said something new to all whom it has been given.
pub fn all_are_served(cut: u32) -> Result<bool> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let mut all = flows.iter().filter_map(Result::ok);
    Ok(all.all(|(_, has)| has.cut != cut || has.served != 0 || has.over != 0))
}

/// Removes those that are over, and have been for as long, and gives how many
/// are left. Nothing is said on one of them for the second time after a minute.
pub fn weed(cut: u32, over: Duration) -> Result<usize> {
    let mut flows = table::<FlowKey, Has>(FLOWS)?;
    let now = now();
    let all: Vec<(FlowKey, Has)> = flows.iter().filter_map(Result::ok).collect();
    let (mut left, mut gone) = (0, vec![]);
    for (flow, has) in all.into_iter().filter(|(_, has)| has.cut == cut) {
        if has.is_over() && u128::from(now.saturating_sub(has.last)) > over.as_nanos() {
            let _ = flows.remove(&flow);
            gone.push(Flow::from(flow));
        } else {
            left += 1;
        }
    }
    ways::leave(&gone);
    Ok(left)
}

/// From now on everybody who comes to these doors stays with his others: those
/// of these addresses are the cut's, and with it they are held.
pub fn expect(cut: u32, doors: &Doors, peers: &[Ipv4Addr]) -> Result<()> {
    let _turn = turn()?;
    let mut shares = table::<Door, Share>(SHARES)?;
    for door in doors.all().filter(|_| doors.together) {
        let mut share = shares.get(&door, 0).unwrap_or_default();
        share.together = cut;
        shares.insert(&door, &share, 0)?;
    }
    house(doors, peers, cut, BPF_ANY)
}

/// These stay with the original, unless they are somebody's already.
pub fn stay(doors: &Doors, peers: &[Ipv4Addr]) -> Result<()> {
    house(doors, peers, 0, BPF_NOEXIST)
}

fn house(doors: &Doors, peers: &[Ipv4Addr], cut: u32, how: u64) -> Result<()> {
    let data = Path::new(PINS).join(HOMES);
    let data = MapData::from_pin(&data).with_context(|| format!("opening {}", data.display()))?;
    let mut homes: HashMap<MapData, Home, u32> =
        HashMap::try_from(aya::maps::Map::LruHashMap(data))?;
    for (door, peer) in doors
        .all()
        .flat_map(|door| peers.iter().map(move |peer| (door, peer)))
    {
        let home = Home {
            machine: door.machine,
            peer: peer.octets(),
            port: door.port,
            pad: [0; 2],
        };
        match homes.insert(&home, &cut, how) {
            Err(_) if how == BPF_NOEXIST && homes.get(&home, 0).is_ok() => {}
            done => done?,
        }
    }
    Ok(())
}

/// Whether one more copy can get its share of the new connections.
pub fn has_room(doors: &Doors) -> Result<()> {
    let Ok(shares) = table::<Door, Share>(SHARES) else {
        return Ok(()); // the valve is not there yet
    };
    for (door, port) in doors.all().zip(&doors.ports) {
        let share = shares.get(&door, 0).unwrap_or_default();
        ensure!(
            share.cuts().len() < COPIES,
            "port {port} is shared with {COPIES} copies already"
        );
    }
    Ok(())
}

/// From now on the copy of this cut is one of those that new connections to
/// these doors go to in turn. May be done twice.
pub fn share(cut: u32, doors: &Doors) -> Result<()> {
    let _turn = turn()?;
    let mut shares = table::<Door, Share>(SHARES)?;
    for (door, port) in doors.all().zip(&doors.ports) {
        let mut share = shares.get(&door, 0).unwrap_or_default();
        let mut cuts = share.cuts().to_vec();
        if !cuts.contains(&cut) {
            if cuts.len() == COPIES {
                bail!("port {port} is shared with {COPIES} copies already");
            }
            cuts.push(cut);
            if doors.together {
                share.together = cut;
            }
            shares.insert(&door, &share.with(&cuts), 0)?;
        }
    }
    Ok(())
}

/// New connections do not go to the copy of this cut any more, whoever they are
/// from.
pub fn unshare(cut: u32) -> Result<()> {
    let _turn = turn()?;
    let Ok(mut shares) = table::<Door, Share>(SHARES) else {
        return Ok(());
    };
    let all: Vec<(Door, Share)> = shares.iter().filter_map(Result::ok).collect();
    for (door, mut share) in all {
        let mut cuts = share.cuts().to_vec();
        cuts.retain(|one| *one != cut);
        let is_in_it = cuts.len() < share.cuts().len() || share.together == cut;
        // Those who are together stay so with whoever is left.
        if share.together == cut {
            share.together = cuts.first().copied().unwrap_or_default();
        }
        // Another cut may want them together before it has a copy.
        if cuts.is_empty() && share.together == 0 {
            shares.remove(&door)?;
        } else if is_in_it {
            shares.insert(&door, &share.with(&cuts), 0)?;
        }
    }
    let pin = Path::new(PINS).join(HOMES);
    let Ok(data) = MapData::from_pin(&pin) else {
        return Ok(());
    };
    let mut homes: HashMap<MapData, Home, u32> =
        HashMap::try_from(aya::maps::Map::LruHashMap(data))?;
    let all: Vec<(Home, u32)> = homes.iter().filter_map(Result::ok).collect();
    for (home, at) in all {
        let door = Door {
            machine: home.machine,
            port: home.port,
            pad: [0; 2],
        };
        if at == cut || at == 0 && shares.get(&door, 0).is_err() {
            let _ = homes.remove(&home); // it may have been forgotten just now
        }
    }
    Ok(())
}

/// A copy that has been given its connections, where it can be found.
pub struct Given {
    tap: u32,
    pub address: Ipv4Addr,
}

impl Given {
    pub fn of(cut: u32) -> Result<Self> {
        let value = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?;
        Ok(Self {
            tap: value.copy_tap,
            address: value.copy_address.into(),
        })
    }

    /// The copy may speak by its own address as well.
    pub fn is_its_own(&self) -> Result<()> {
        table::<u32, [u8; 4]>(OWN)?.insert(&self.tap, &self.address.octets(), 0)?;
        Ok(())
    }
}

/// Whether the taps of a cut are there that its connections need: both, or only
/// the original's if the copy may be on another worker.
pub fn stands(cut: u32) -> Result<bool> {
    let value = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?;
    let is_far = ways::are_far(cut)?;
    let all = fs::read_dir("/sys/class/net")?.flatten();
    let all = all.filter_map(|one| index(one.file_name().to_str()?).ok());
    let there: Vec<u32> = all.collect();
    Ok(there.contains(&value.original_tap) && (is_far || there.contains(&value.copy_tap)))
}

/// Forgets a cut whose connections are over.
pub fn forget(cut: u32) -> Result<()> {
    unshare(cut)?;
    let _turn = turn()?;
    lose(&flows(cut)?)?;
    ways::sweep()?;
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    if let Ok(value) = cuts.get(&cut, 0)
        && let Ok(mut own) = table::<u32, [u8; 4]>(OWN)
    {
        let _ = own.remove(&value.copy_tap);
    }
    cuts.remove(&cut)?;
    let mut seen = table::<SeenKey, Seen>(SEEN)?;
    for what in 0..7 {
        let _ = seen.remove(&SeenKey { place: cut, what });
    }
    Ok(())
}

/// The clock of the valve's programs, in nanoseconds.
fn now() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: there is room for the time.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    u64::try_from(now.tv_sec * 1_000_000_000 + now.tv_nsec).unwrap_or_default()
}

/// Every connection, its owner, and what the valve saw, times in milliseconds
/// before now.
pub fn show() -> Result<()> {
    let now = now();
    let flows = table::<FlowKey, Has>(FLOWS)?;
    for (cut, value) in table::<u32, CutValue>(CUTS)?.iter().filter_map(Result::ok) {
        let owner = match value.owner {
            0 => "the original",
            1 => "nobody",
            _ => "the copy",
        };
        let how = match value.how {
            0 => "",
            1 => ", which may answer by the far way",
            _ => ", by the far way",
        };
        say!("cut {cut}: owned by {owner}{how}");
        for (flow, has) in flows.iter().filter_map(Result::ok) {
            if has.cut == cut {
                let over = if has.is_over() { ", over" } else { "" };
                say!("  {}{over}", Flow::from(flow));
            }
        }
    }
    ways::show()?;
    for (door, share) in table::<Door, Share>(SHARES)?.iter().filter_map(Result::ok) {
        let (address, port) = (Ipv4Addr::from(door.machine), u16::from_be_bytes(door.port));
        let how = match share.together {
            0 => "",
            _ => ", all of one address to the same",
        };
        say!(
            "{address}:{port}: new ones go to the original and to {:?}{how}",
            share.cuts()
        );
    }
    let mut all: Vec<(SeenKey, Seen)> = table::<SeenKey, Seen>(SEEN)?
        .iter()
        .filter_map(Result::ok)
        .collect();
    all.sort_by_key(|(_, seen)| seen.first);
    #[expect(clippy::cast_precision_loss, reason = "for people to read")]
    let ago = |at: u64| now.saturating_sub(at) as f64 / 1e6;
    for (key, seen) in all {
        say!(
            "{:>6} {:<40} {:>8} frames {:>12} bytes, from {:>10.1} to {:>10.1} ms ago",
            key.place,
            WHAT.get(key.what as usize).unwrap_or(&"?"),
            seen.frames,
            seen.bytes,
            ago(seen.first),
            ago(seen.last),
        );
    }
    Ok(())
}
