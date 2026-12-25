//! The worker's side of the valve: its programs on the taps, and its maps,
//! which hold who owns a connection. Everything is pinned, so a connection
//! keeps its owner when this program ends or is killed.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aya::maps::{HashMap, MapData};
use aya::programs::SchedClassifier;
use aya::programs::links::{FdLink, LinkOrder};
use aya::programs::tc::{TcAttach, TcAttachType};
use aya::{Ebpf, EbpfLoader, Pod};
use serde::{Deserialize, Serialize};

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/valve.bpf.o"));

const PINS: &str = "/sys/fs/bpf/cleave";
const FLOWS: &str = "FLOWS";
const CUTS: &str = "CUTS";
const SEEN: &str = "SEEN";

/// A connection, from the machine's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
}

// SAFETY: plain integers, 24 bytes without padding.
unsafe impl Pod for CutValue {}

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
fn hardware(address: Ipv4Addr) -> [u8; 6] {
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
    for map in [FLOWS, CUTS, SEEN] {
        loader.map_pin_path(map, pins.join(map));
    }
    loader.load(OBJECT).context("loading the valve")
}

fn attach(ebpf: &mut Ebpf, program: &str, tap: &str, kind: TcAttachType) -> Result<()> {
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
    let pin = Path::new(PINS).join(format!("{tap}-{program}"));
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
    attach(&mut ebpf, "original_out", tap, TcAttachType::Ingress)?;
    attach(&mut ebpf, "original_in", tap, TcAttachType::Egress)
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
    };
    cuts.insert(&cut, &value, 0)?;
    let mut table = table::<FlowKey, u32>(FLOWS)?;
    for flow in flows {
        if let Ok(other) = table.get(&FlowKey::from(*flow), 0) {
            cuts.remove(&cut)?;
            bail!("{flow} belongs to cut {other} already");
        }
    }
    for flow in flows {
        table.insert(&FlowKey::from(*flow), &cut, 0)?;
    }
    value.owner = Owner::Nobody as u32;
    cuts.insert(&cut, &value, 0)?;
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
    let flows = table::<FlowKey, u32>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    Ok(all
        .filter(|(_, of)| *of == cut)
        .map(|(flow, _)| Flow::from(flow))
        .collect())
}

/// Forgets a cut whose connections are over.
pub fn forget(cut: u32) -> Result<()> {
    let _turn = turn()?;
    let mut table_of_flows = table::<FlowKey, u32>(FLOWS)?;
    for flow in flows(cut)? {
        let flow = FlowKey::from(flow);
        // The client may have begun another one just now.
        if let Err(error) = table_of_flows.remove(&flow)
            && table_of_flows.get(&flow, 0).is_ok()
        {
            return Err(error.into());
        }
    }
    table::<u32, CutValue>(CUTS)?.remove(&cut)?;
    let mut seen = table::<SeenKey, Seen>(SEEN)?;
    for what in 0..7 {
        let _ = seen.remove(&SeenKey { place: cut, what });
    }
    Ok(())
}

/// Every connection, its owner, and what the valve saw, times in milliseconds
/// before now.
pub fn show() -> Result<()> {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: there is room for the time.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    let now = u64::try_from(now.tv_sec * 1_000_000_000 + now.tv_nsec)?;
    let flows = table::<FlowKey, u32>(FLOWS)?;
    for (cut, value) in table::<u32, CutValue>(CUTS)?.iter().filter_map(Result::ok) {
        let owner = match value.owner {
            0 => "the original",
            1 => "nobody",
            _ => "the copy",
        };
        say!("cut {cut}: owned by {owner}");
        for (flow, of) in flows.iter().filter_map(Result::ok) {
            if of == cut {
                say!("  {}", Flow::from(flow));
            }
        }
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
