//! The worker's side of the valve: its programs on the taps, and its maps,
//! which hold who owns a connection. Everything is pinned, so a connection
//! keeps its owner when this program ends or is killed.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::fs;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use aya::maps::{HashMap, MapData};
use aya::programs::SchedClassifier;
use aya::programs::links::{FdLink, LinkOrder};
use aya::programs::tc::{TcAttach, TcAttachType};
use aya::{Ebpf, Pod};
use aya::{TestRun, TestRunOptions};
use serde::{Deserialize, Serialize};

use crate::clients::Hops;
use crate::cut;
use crate::pins::{self, attach, device, index, number, table, turn};

pub mod ways;

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/valve.bpf.o"));

const FLOWS: &str = "FLOWS";
const CUTS: &str = "CUTS";
const SEEN: &str = "SEEN";
const SHARES: &str = "SHARES";
const OWN: &str = "OWN";
const HOMES: &str = "HOMES";
const LATER: &str = "LATER";
const LISTENS: &str = "LISTENS";
const SPOKEN: &str = "SPOKEN";
const LEAVES: &str = "LEAVES";
const BESIDE: &str = "BESIDE";
const OTHERS: &str = "OTHERS";
const KNOWS: &str = "KNOWS";
const MAPS: [&str; 16] = [
    FLOWS,
    CUTS,
    SEEN,
    SHARES,
    HOMES,
    LATER,
    LISTENS,
    SPOKEN,
    OWN,
    LEAVES,
    BESIDE,
    OTHERS,
    "OWNS",
    KNOWS,
    ways::WAYS,
    ways::FARS,
];

/// How long after its end something may still be said on a connection.
pub const LAST_WORDS: Duration = Duration::from_secs(60);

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
    is: u32,
    pad: u32,
    until: u64,
}

/// What a cut is: whose somebody new is may have been decided at the edge.
pub const HAS_AN_EDGE: u32 = 1;
/// The original has started again since: what it had is gone.
const IS_ANOTHER: u32 = 2;

// SAFETY: plain integers, 48 bytes without padding.
unsafe impl Pod for CutValue {}

/// How a connection that a copy has comes to its end.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ending {
    over: u32,
    heard: u32,
    last: u32,
}

impl Ending {
    /// Both ends have said that nothing more comes, or the copy has broken off. If
    /// the client has, the copy is asked as well.
    pub fn is_over(self) -> bool {
        self.over & 3 == 3
    }
}

/// Who has a connection, and how far it is.
#[repr(C)]
#[derive(Clone, Copy)]
struct Has {
    cut: u32,
    begun: u32,
    ending: Ending,
    said: u32,
    served: u8,
    young: u8,
    hop: [u8; 6],
    last: u64,
    goes_by: [u8; 2],
    pad: [u8; 6],
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Has {}

impl Has {
    fn by(cut: u32) -> Self {
        Self {
            cut,
            begun: 0,
            ending: Ending::default(),
            said: 0,
            served: 0,
            young: 0,
            hop: [0; 6],
            last: 0,
            goes_by: [0; 2],
            pad: [0; 6],
        }
    }

    /// Until somebody says something on it this is all that is known of where it leads.
    fn to(cut: u32, flow: &Flow, hops: &Hops) -> Self {
        let hop = hops.to(*flow.peer.ip()).unwrap_or_default();
        Self {
            hop,
            ..Self::by(cut)
        }
    }

    fn is_over(&self) -> bool {
        self.ending.is_over()
    }
}

/// The port by which the other end knows a connection of the machine on this tap.
#[repr(C)]
#[derive(Clone, Copy)]
struct Other {
    port: [u8; 2],
    pad: [u8; 2],
    tap: u32,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Other {}

/// How far each end of a connection is in what it says, and who was the last.
#[repr(C)]
#[derive(Clone, Copy)]
struct Spoken {
    said: u32,
    heard: u32,
    last: u32,
    over: u32,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Spoken {}

const MACHINE_SPOKE: u32 = 1;

/// What the valve has heard on a connection of the machine's.
#[derive(Clone, Copy)]
pub struct Heard {
    /// The last word was the machine's.
    pub is_ours: bool,
    /// One of the two has nothing more to say.
    pub is_over: bool,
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
    /// The cut whose copy gets all of them.
    alone: u32,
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
            alone: self.alone,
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

impl Home {
    fn door(&self) -> Door {
        Door {
            machine: self.machine,
            port: self.port,
            pad: [0; 2],
        }
    }
}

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

/// What the fence has dropped: this is counted for its tap, and all before it for a cut.
const FENCED: u32 = 7;
/// What somebody has said to the copy.
const COPY_HEARD: u32 = 6;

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

/// Whether this is the worker that has the tap.
pub fn is_here(tap: &str) -> bool {
    device(tap).exists()
}

/// Puts the valve on the tap of a machine whose connections may leave. Open
/// until a connection is held. If this is not for a cut that is the only one,
/// it is for what is there already: lists of another version stay.
pub fn guard_original(tap: &str, cut: Option<u32>) -> Result<()> {
    let turn = turn()?;
    let mut ebpf = match pins::load(&turn, OBJECT, &MAPS) {
        Err(_) if cut.is_some_and(cut::is_alone) => {
            pins::clear(&turn)?;
            pins::load(&turn, OBJECT, &MAPS)?
        }
        done => done?,
    };
    guard_with(&mut ebpf, tap)
}

const OUT: &str = "original_out";
const IN: &str = "original_in";

fn guard_with(ebpf: &mut Ebpf, tap: &str) -> Result<()> {
    attach(ebpf, IN, tap, TcAttachType::Egress)?;
    attach(ebpf, OUT, tap, TcAttachType::Ingress)
}

/// The machine on this tap leaves as a whole, with this cut: from when that is held it
/// says nothing by itself any more, but to those who come by these other doors.
pub fn leaves(tap: &str, cut: u32, beside: &Doors) -> Result<()> {
    let _turn = turn()?;
    let mut doors = table::<Door, u32>(BESIDE)?;
    for door in beside.all() {
        doors.insert(&door, &cut, 0)?;
    }
    table::<u32, u32>(LEAVES)?.insert(&index(tap)?, &cut, 0)?;
    Ok(())
}

/// The original of this cut may speak again, whatever it is.
pub fn speaks_again(cut: u32) -> Result<()> {
    let _turn = turn()?;
    // This node may have started again, or another version was here, and only some of the
    // lists have been made anew beside what that has left.
    let (Ok(mut leaves), Ok(mut doors)) = (table::<u32, u32>(LEAVES), table::<Door, u32>(BESIDE))
    else {
        return Ok(());
    };
    let all: Vec<(u32, u32)> = leaves.iter().filter_map(Result::ok).collect();
    for (tap, _) in all.iter().filter(|(_, with)| *with == cut) {
        leaves.remove(tap)?;
    }
    let all: Vec<(Door, u32)> = doors.iter().filter_map(Result::ok).collect();
    for (door, _) in all.iter().filter(|(_, with)| *with == cut) {
        doors.remove(door)?;
    }
    Ok(())
}

/// The valve on this tap has been told what every copy of its machine has with others. So whatever
/// the original begins there is nobody else's, and whoever leads the answers may be told so.
pub fn knows_all(tap: &str) -> Result<()> {
    let _turn = turn()?;
    table::<u32, u32>(KNOWS)?.insert(&index(tap)?, &1, 0)?;
    Ok(())
}

/// Whether the original of this cut has another tap by this name than the one that is
/// known, as it has when it has started again.
pub fn has_another(tap: &str, cut: u32) -> Result<bool> {
    let value = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?;
    Ok(index(tap).is_ok_and(|index| index != value.original_tap))
}

/// Whether the original of this cut has started again since, as far as the valve has been told.
pub fn is_another(cut: u32) -> Result<bool> {
    Ok(table::<u32, CutValue>(CUTS)?.get(&cut, 0)?.is & IS_ANOTHER != 0)
}

/// The valve for an original that starts again, ready before it does.
pub struct Guard(Ebpf);

impl Guard {
    pub fn ready() -> Result<Self> {
        let mut ebpf = pins::load(&turn()?, OBJECT, &MAPS)?;
        for one in [IN, OUT] {
            pins::taken(&mut ebpf, one)?;
        }
        Ok(Self(ebpf))
    }

    /// What is said to the original on a connection that its copy has still goes there,
    /// and to it only what is its own. Gives how many frames it has said by then: they
    /// may have told somebody that there is no such connection. May be done twice, and by
    /// whoever stays with another copy of the same machine: these are all the cuts of it that
    /// have one.
    pub fn put(&mut self, tap: &str, cut: u32, all: &[u32]) -> Result<u64> {
        let turn = turn()?;
        let mut cuts = table::<u32, CutValue>(CUTS)?;
        let is = index(tap)?;
        let is_on = |one: CutValue| one.original_tap == is && one.is & IS_ANOTHER != 0;
        let before = if all.iter().any(|one| cuts.get(one, 0).is_ok_and(is_on)) {
            0
        } else {
            guard_with(&mut self.0, tap)?;
            number(tap, "statistics/rx_packets")?
        };
        // One of the others may not have been taken up again yet.
        for one in all {
            if let Ok(mut value) = cuts.get(one, 0) {
                value.original_tap = is;
                value.is |= IS_ANOTHER;
                cuts.insert(one, &value, 0)?;
            }
        }
        drop(turn);
        speaks_again(cut)?;
        Ok(before)
    }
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
    let mut ebpf = pins::load(&turn()?, OBJECT, &MAPS)?;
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
    let pin = pins::pin(&format!("{tap}-copy_out"));
    let _ = fs::remove_file(&pin);
    link.pin(&pin)
        .with_context(|| format!("pinning {}", pin.display()))?;
    Ok(Fence {
        waited,
        before,
        index,
    })
}

/// Whether there is a cut with this number, of whatever version of Cleave.
pub fn knows(cut: u32) -> Result<bool> {
    Ok(pins::first_word(CUTS, cut)?.is_some())
}

/// Who owns the connections of a cut, if the cut is there. Whatever is in the way
/// of knowing it is not taken for a no: a copy would be removed that has some.
pub fn owner(cut: u32) -> Result<Option<Owner>> {
    let Some((owner, long)) = pins::first_word(CUTS, cut)? else {
        return Ok(None);
    };
    ensure!(
        long == size_of::<CutValue>(),
        "cut {cut} is open with another version of Cleave, and only that one can end it"
    );
    Ok(Some(match owner {
        0 => Owner::Original,
        1 => Owner::Nobody,
        _ => Owner::Copy,
    }))
}

/// Until when the kernel does something for somebody, by its own clock.
pub type Until = u64;

/// From now on it is known who was the last to say something on a connection of
/// this machine's: of those on which anything is said.
pub fn listen(machine: Ipv4Addr, within: Duration) -> Result<Until> {
    let _turn = turn()?;
    // What was heard another time says nothing any more.
    let mut spoken = spoken_by_all()?;
    let all: Vec<FlowKey> = spoken.keys().filter_map(Result::ok).collect();
    for flow in all.iter().filter(|one| one.machine == machine.octets()) {
        let _ = spoken.remove(flow);
    }
    let until = pins::now() + u64::try_from(within.as_nanos()).expect("some minutes");
    table::<[u8; 4], Until>(LISTENS)?.insert(&machine.octets(), &until, 0)?;
    Ok(until)
}

/// What has been heard on each connection on which anything was said, if somebody
/// still listens, until then.
pub fn heard(machine: Ipv4Addr, until: Until) -> Result<BTreeMap<Flow, Heard>> {
    let listens = table::<[u8; 4], Until>(LISTENS)?.get(&machine.octets(), 0);
    ensure!(
        listens.is_ok_and(|is| is_still(is, until)),
        "something may have been said unheard: another command has been at the same machine, or \
         that took too long"
    );
    let spoken = spoken_by_all()?;
    let all = spoken.iter().filter_map(Result::ok);
    let all = all.filter(|(flow, _)| flow.machine == machine.octets());
    Ok(all
        .map(|(flow, one)| {
            let heard = Heard {
                is_ours: one.last == MACHINE_SPOKE,
                is_over: one.over != 0,
            };
            (Flow::from(flow), heard)
        })
        .collect())
}

/// Whether something is as somebody has begun it, and not over.
fn is_still(is: Until, begun: Until) -> bool {
    is == begun && pins::now() < is
}

fn spoken_by_all() -> Result<HashMap<MapData, FlowKey, Spoken>> {
    let data = pins::pin(SPOKEN);
    let data = MapData::from_pin(&data).with_context(|| format!("opening {}", data.display()))?;
    Ok(HashMap::try_from(aya::maps::Map::LruHashMap(data))?)
}

/// For this time nobody may ask the machine anything by these doors, by the
/// kernel's own clock: whoever does has to say it again. What it says is heard, and
/// whoever has begun to ask may say the rest.
pub fn ask_later(doors: &Doors, within: Duration) -> Result<Until> {
    let _turn = turn()?;
    let until = pins::now() + u64::try_from(within.as_nanos()).expect("some seconds");
    let mut later = table::<Door, Until>(LATER)?;
    for door in doors.all() {
        later.insert(&door, &until, 0)?;
    }
    Ok(until)
}

/// Everybody may ask again, and nobody listens any more. Says whether until now
/// somebody has listened all the while, and nobody could ask: until then, as it
/// was said. Another command may have ended it, and begun it anew.
pub fn ask_now(doors: &Doors, heard: Until, shut: Until) -> Result<bool> {
    let _turn = turn()?;
    let mut was_quiet = false;
    if let Ok(mut listens) = table::<[u8; 4], Until>(LISTENS) {
        let machine = doors.address.octets();
        was_quiet = listens
            .get(&machine, 0)
            .is_ok_and(|until| is_still(until, heard));
        let _ = listens.remove(&machine);
    }
    let Ok(mut later) = table::<Door, Until>(LATER) else {
        return Ok(false); // this node has started again, or never had to wait
    };
    let is_shut = |door| later.get(&door, 0).is_ok_and(|until| is_still(until, shut));
    was_quiet &= doors.all().all(is_shut);
    for door in doors.all() {
        if let Err(error) = later.remove(&door)
            && later.get(&door, 0).is_ok()
        {
            return Err(error.into());
        }
    }
    Ok(was_quiet)
}

/// Holds connections: from now on nobody speaks on them. If there is no decision
/// within this time they are the original's again, by the kernel's own clock.
pub fn hold(
    cut: u32,
    tap: &str,
    address: Ipv4Addr,
    flows: &[Flow],
    hops: &Hops,
    is: u32,
    within: Option<Duration>,
) -> Result<()> {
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
        original_mac: hardware(address),
        copy_mac: [0; 6],
        copy_address: [0; 4],
        how: 0,
        is,
        pad: 0,
        until: 0,
    };
    cuts.insert(&cut, &value, 0)?;
    if let Err(error) = are_nobodys(flows, cut) {
        cuts.remove(&cut)?;
        return Err(error);
    }
    let mut table = table::<FlowKey, Has>(FLOWS)?;
    for flow in flows {
        table.insert(&FlowKey::from(*flow), &Has::to(cut, flow, hops), 0)?;
    }
    value.owner = Owner::Nobody as u32;
    value.until = within.map_or(0, |within| {
        pins::now() + u64::try_from(within.as_nanos()).expect("some seconds")
    });
    cuts.insert(&cut, &value, 0)?;
    Ok(())
}

/// None of them belongs to another cut.
fn are_nobodys(flows: &[Flow], cut: u32) -> Result<()> {
    let table = table::<FlowKey, Has>(FLOWS)?;
    for flow in flows {
        if let Ok(Has { cut: other, .. }) = table.get(&FlowKey::from(*flow), 0) {
            ensure!(
                other == cut,
                "{flow} belongs to cut {other} already, whose copy has a connection of the same two \
                 ends still: once that is over this can be done, or once `cleave drain {other}` has \
                 ended that cut"
            );
        }
    }
    Ok(())
}

/// Holds more connections with those that a cut holds. Gives those of them that the
/// other end knows by another port than the machine, and by which: it has started again
/// since a copy got the machine's.
pub fn hold_more(cut: u32, flows: &[Flow], hops: &Hops) -> Result<Vec<(Flow, u16)>> {
    let _turn = turn()?;
    ensure!(owner(cut)? == Some(Owner::Nobody), "nothing is held");
    if flows.is_empty() {
        return Ok(vec![]);
    }
    are_nobodys(flows, cut)?;
    let others = table::<FlowKey, Other>(OTHERS)?;
    let tap = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?.original_tap;
    let mut table = table::<FlowKey, Has>(FLOWS)?;
    let mut by_others = vec![];
    for flow in flows {
        let key = FlowKey::from(*flow);
        let mut has = Has::to(cut, flow, hops);
        if let Ok(other) = others.get(&key, 0)
            && other.tap == tap
        {
            has.goes_by = other.port;
            by_others.push((*flow, u16::from_be_bytes(other.port)));
        }
        table.insert(&key, &has, 0)?;
    }
    Ok(by_others)
}

/// Somebody owns the held connections from now on, unless somebody does already.
/// It is decided in the kernel, where the time for it may be over in the same
/// moment: between a look and a write from here it could be.
fn decide(cut: u32, owner: Owner, tap: u32, mac: [u8; 6], copy: Ipv4Addr) -> Result<()> {
    // Whoever changes something else of a cut writes all of it, and must not have read it before.
    let turn = turn()?;
    let mut ebpf = pins::load(&turn, OBJECT, &MAPS)?;
    let program: &mut SchedClassifier = ebpf
        .program_mut("decide")
        .context("no program decide")?
        .try_into()?;
    program.load().context("the kernel refuses decide")?;
    let asked = [
        &[0; 14][..],
        &cut.to_ne_bytes(),
        &(owner as u32).to_ne_bytes(),
        &tap.to_ne_bytes(),
        &mac,
        &copy.octets(),
    ]
    .concat();
    let mut options = TestRunOptions::new();
    options.data_in = Some(&asked);
    let said = program.test_run(options).context("running decide")?;
    ensure!(
        said.return_value == 0,
        "the connections of cut {cut} are not held"
    );
    Ok(())
}

/// The decision, one write: the held connections belong to the copy.
///
/// `fenced` is the tap the fence went up on, if the caller knows: a tap of the
/// same name made since would stand open.
pub fn give(cut: u32, tap: &str, fenced: Option<u32>, copy: Ipv4Addr) -> Result<()> {
    owner(cut)?.with_context(|| format!("there is no cut {cut}"))?;
    let copy_tap = index(tap)?;
    if fenced.is_some_and(|fenced| fenced != copy_tap) {
        bail!("{tap} is another device than the one the fence is on");
    }
    decide(cut, Owner::Copy, copy_tap, hardware(copy), copy)
}

/// Before the decision for a copy on another worker: it is known here by its address, and each
/// connection has a way to it. Gives these ways, which the copy has to know as well.
pub fn leads_there(cut: u32, copy: Ipv4Addr) -> Result<Vec<(Flow, u16)>> {
    let _turn = turn()?;
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    let mut value = cuts.get(&cut, 0)?;
    ensure!(
        value.owner == Owner::Nobody as u32,
        "the connections of cut {cut} are not held"
    );
    // If the time for it has been over since, the kernel sees that again.
    (value.copy_mac, value.copy_address, value.how) = (hardware(copy), copy.octets(), ways::FAR);
    cuts.insert(&cut, &value, 0)?;
    ways::all_of(cut)
}

/// And the decision.
pub fn give_there(cut: u32, copy: Ipv4Addr) -> Result<()> {
    decide(cut, Owner::Copy, 0, hardware(copy), copy)
}

/// The decision has been made, and then this node has forgotten everything: it
/// has started again. A copy that is reached without it is known here again,
/// but nothing leads to it from here any more.
pub fn regain(cut: u32, address: Ipv4Addr, copy: Ipv4Addr, is: u32) -> Result<()> {
    let _ebpf = pins::load(&turn()?, OBJECT, &MAPS)?;
    let value = CutValue {
        owner: Owner::Copy as u32,
        original_tap: 0,
        copy_tap: 0,
        original_mac: hardware(address),
        copy_mac: hardware(copy),
        copy_address: copy.octets(),
        how: ways::FAR,
        is,
        pad: 0,
        until: 0,
    };
    table::<u32, CutValue>(CUTS)?.insert(&cut, &value, BPF_NOEXIST)?;
    Ok(())
}

/// The copy still has these connections, which the machine had begun with others, some of
/// them by another port than the copy knows. This node has forgotten that, and is told
/// again: an original that starts again is to begin none that has both ends of one of them.
pub fn know(cut: u32, flows: &[Flow], by_others: &[(Flow, u16)]) -> Result<()> {
    let _turn = turn()?;
    let mut table = table::<FlowKey, Has>(FLOWS)?;
    for flow in flows {
        let (key, mut has) = (FlowKey::from(*flow), Has::by(cut));
        if let Some((_, port)) = by_others.iter().find(|(one, _)| one == flow) {
            has.goes_by = port.to_be_bytes();
        }
        if let Err(error) = table.insert(&key, &has, BPF_NOEXIST)
            && table.get(&key, 0).is_err()
        {
            return Err(error.into());
        }
    }
    Ok(())
}

/// The other decision: nothing has happened. It may have been made already, when
/// the time was over.
pub fn home(cut: u32) -> Result<()> {
    owner(cut)?.with_context(|| format!("there is no cut {cut}"))?;
    let decided = decide(cut, Owner::Original, 0, [0; 6], Ipv4Addr::UNSPECIFIED);
    match owner(cut)? {
        Some(Owner::Original) => Ok(()),
        _ => decided,
    }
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

/// The same, less those whose client has only begun, or seems to have: until he
/// goes on it may be a stray segment, and he is connected to the original.
pub fn standing(cut: u32) -> Result<Vec<Flow>> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    Ok(all
        .filter(|(_, has)| has.cut == cut && has.young == 0)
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

/// Those of a cut whose clients have begun since then, or have said so again.
pub fn begun_since(cut: u32, then: u64) -> Result<HashSet<Flow>> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    Ok(all
        .filter(|(_, has)| has.cut == cut && !has.is_over() && has.last > then)
        .map(|(flow, _)| Flow::from(flow))
        .collect())
}

/// These connections of a cut are its copy's no more. Whoever says something on
/// one hears from the original that there is none. Not so if he has begun it since then,
/// or has said so again: it may be there by now.
pub fn lose(which: &[Flow], then: u64) -> Result<()> {
    let mut flows = table::<FlowKey, Has>(FLOWS)?;
    let mut lost = vec![];
    for one in which {
        let flow = FlowKey::from(*one);
        if flows.get(&flow, 0).is_ok_and(|has| has.last > then) {
            continue;
        }
        // The client may have begun another one just now.
        if let Err(error) = flows.remove(&flow)
            && flows.get(&flow, 0).is_ok()
        {
            return Err(error.into());
        }
        lost.push(*one);
    }
    ways::leave(&lost);
    Ok(())
}

/// Those to whom the copy has said something new since it was given them, and all.
#[derive(Clone, Copy)]
pub struct Served {
    pub some: usize,
    pub of: usize,
}

impl Served {
    pub fn is_all(self) -> bool {
        self.some == self.of
    }
}

/// To how many of these it has. Whose connection is over wants nothing more.
pub fn are_served(cut: u32, is_one: impl Fn(&Flow) -> bool) -> Result<Served> {
    let flows = table::<FlowKey, Has>(FLOWS)?;
    let all = flows.iter().filter_map(Result::ok);
    let all = all.filter(|(_, has)| has.cut == cut && has.ending.over == 0);
    let all = all.filter(|(key, _)| is_one(&Flow::from(*key)));
    let served: Vec<bool> = all.map(|(_, has)| has.served != 0).collect();
    Ok(Served {
        some: served.iter().filter(|one| **one).count(),
        of: served.len(),
    })
}

/// Whether anybody has said anything to the copy since it was given them.
pub fn has_heard(cut: u32) -> Result<bool> {
    let key = SeenKey {
        place: cut,
        what: COPY_HEARD,
    };
    Ok(table::<SeenKey, Seen>(SEEN)?.get(&key, 0).is_ok())
}

/// Removes those that are over, and have been for as long, and gives how many
/// are left. Nothing is said on one of them for the second time after a minute.
pub fn weed(cut: u32, over: Duration) -> Result<usize> {
    let mut flows = table::<FlowKey, Has>(FLOWS)?;
    let now = pins::now();
    let all: Vec<(FlowKey, Has)> = flows.iter().filter_map(Result::ok).collect();
    let (mut left, mut gone) = (0, vec![]);
    let is_old =
        |has: &Has| has.is_over() && u128::from(now.saturating_sub(has.last)) > over.as_nanos();
    for (flow, has) in all.into_iter().filter(|(_, has)| has.cut == cut) {
        // By the same port he may have begun another one since all of them were read.
        if is_old(&has) && flows.get(&flow, 0).is_ok_and(|has| is_old(&has)) {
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

/// From now on everybody who comes to these doors is the cut's: held with it, and
/// then its copy's.
pub fn expect_all(cut: u32, doors: &Doors) -> Result<()> {
    let _turn = turn()?;
    let mut shares = table::<Door, Share>(SHARES)?;
    for door in doors.all() {
        let mut share = shares.get(&door, 0).unwrap_or_default();
        share.alone = cut;
        shares.insert(&door, &share, 0)?;
    }
    Ok(())
}

/// These stay with the original, unless they are somebody's already.
pub fn stay(doors: &Doors, peers: &[Ipv4Addr]) -> Result<()> {
    house(doors, peers, 0, BPF_NOEXIST)
}

/// The cut has come to nothing. Whoever was to leave with it stays with the
/// original, and so does what he begins later: another copy may have others who
/// stay together, and without this he would be shared out anew.
pub fn stay_after_all(cut: u32) -> Result<()> {
    let _turn = turn()?;
    let (Ok(shares), Ok(mut homes)) = (table::<Door, Share>(SHARES), homes()) else {
        return Ok(()); // the valve is not there, or not any more
    };
    let all: Vec<(Home, u32)> = homes.iter().filter_map(Result::ok).collect();
    for (home, _) in all.into_iter().filter(|(_, at)| *at == cut) {
        let share = shares.get(&home.door(), 0).unwrap_or_default();
        if share.together != 0 && share.cuts().iter().any(|one| *one != cut) {
            homes.insert(&home, &0, 0)?;
        }
    }
    Ok(())
}

fn homes() -> Result<HashMap<MapData, Home, u32>> {
    let data = pins::pin(HOMES);
    let data = MapData::from_pin(&data).with_context(|| format!("opening {}", data.display()))?;
    Ok(HashMap::try_from(aya::maps::Map::LruHashMap(data))?)
}

fn house(doors: &Doors, peers: &[Ipv4Addr], cut: u32, how: u64) -> Result<()> {
    let mut homes = homes()?;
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
        let is_in_it =
            cuts.len() < share.cuts().len() || share.together == cut || share.alone == cut;
        if share.alone == cut {
            share.alone = 0;
        }
        // Those who are together stay so with whoever is left.
        if share.together == cut {
            share.together = cuts.first().copied().unwrap_or_default();
        }
        // Another cut may want them together before it has a copy.
        if cuts.is_empty() && share.together == 0 && share.alone == 0 {
            shares.remove(&door)?;
        } else if is_in_it {
            shares.insert(&door, &share.with(&cuts), 0)?;
        }
    }
    let Ok(mut homes) = homes() else {
        return Ok(());
    };
    let all: Vec<(Home, u32)> = homes.iter().filter_map(Result::ok).collect();
    for (home, at) in all {
        if at == cut || at == 0 && shares.get(&home.door(), 0).is_err() {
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
        if self.tap == 0 {
            return Ok(()); // no fence is around it
        }
        table::<u32, [u8; 4]>(OWN)?.insert(&self.tap, &self.address.octets(), 0)?;
        Ok(())
    }
}

/// Whether the original of a cut has its tap here, and whether its copy can be
/// reached: by its own, or it may be on another worker.
pub fn are_there(cut: u32) -> Result<(bool, bool)> {
    let value = table::<u32, CutValue>(CUTS)?.get(&cut, 0)?;
    let is_far = ways::are_far(cut)?;
    let all = fs::read_dir("/sys/class/net")?.flatten();
    let all = all.filter_map(|one| index(one.file_name().to_str()?).ok());
    let there: Vec<u32> = all.collect();
    Ok((
        there.contains(&value.original_tap),
        is_far || there.contains(&value.copy_tap),
    ))
}

/// Forgets a cut whose connections are over.
pub fn forget(cut: u32) -> Result<()> {
    unshare(cut)?;
    speaks_again(cut)?;
    let _turn = turn()?;
    lose(&flows(cut)?, u64::MAX)?;
    ways::sweep()?;
    let mut cuts = table::<u32, CutValue>(CUTS)?;
    let mut seen = table::<SeenKey, Seen>(SEEN)?;
    if let Ok(value) = cuts.get(&cut, 0) {
        if let Ok(mut own) = table::<u32, [u8; 4]>(OWN) {
            let _ = own.remove(&value.copy_tap);
        }
        let (place, what) = (value.copy_tap, FENCED);
        let _ = seen.remove(&SeenKey { place, what });
    }
    cuts.remove(&cut)?;
    for what in 0..FENCED {
        let _ = seen.remove(&SeenKey { place: cut, what });
    }
    Ok(())
}

/// Every connection, its owner, and what the valve saw, times in milliseconds
/// before now.
pub fn show() -> Result<()> {
    let now = pins::now();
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
        match share.alone {
            0 => say!(
                "{address}:{port}: new ones go to the original and to {:?}{how}",
                share.cuts()
            ),
            cut => say!("{address}:{port}: new ones go to the copy of cut {cut}, all of them"),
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
