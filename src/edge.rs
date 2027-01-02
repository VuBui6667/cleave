//! The edge: Virtax's ingress node, by which those come who are on none of its
//! networks. There a program (`bpf/edge.bpf.c`) leads them to a copy by a public
//! port of the copy's own, without the original and its worker.
//!
//! This program does both ends of it: on the worker it says what is to be, and
//! on the ingress node, where it is started by a command such as `ssh NODE`, it
//! does so. All of what is to be is said every time, so it can be said again.
//!
//! It does the same for other machines of the cluster that are connected to the
//! original, on their workers and at their taps.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, PipeWriter, Read, Write};
use std::mem;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use aya::Pod;
use aya::maps::{HashMap, Map, MapData};
use aya::programs::SchedClassifier;
use aya::programs::tc::TcAttachType;
use clap::Subcommand;
use serde::{Deserialize, Serialize};

use crate::netlink::Netlink;
use crate::pins::{self, attach, table};
use crate::valve::{Ending, LAST_WORDS};
use crate::vx;

static OBJECT: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/edge.bpf.o"));

const WITH: &str = "EDGE_WITH";
const SHARES: &str = "EDGE_SHARES";
const BACK: &str = "EDGE_BACK";
const OWN: &str = "EDGE_OWN";
const FIRST: &str = "EDGE_FIRST";
const MAPS: [&str; 5] = [WITH, SHARES, BACK, OWN, FIRST];
const PROGRAMS: [(&str, TcAttachType); 2] = [
    // What goes out is understood before anybody is led to where it comes from.
    ("edge_out", TcAttachType::Egress),
    ("edge_in", TcAttachType::Ingress),
];
/// Virtax's own program, on every card by which somebody may come.
const VIRTAX: &str = "at_the_edge";
/// Where this program is, on the ingress node.
const PLACE: &str = "/var/lib/cleave/edge";
/// For how long it waits there until Virtax knows a public port. Then it is ordered again.
const TO_KNOW: Duration = Duration::from_secs(3);
/// For how long those who wait for an order that does not come are waited for.
const TO_LEAVE: Duration = Duration::from_secs(1);
const COPIES: usize = 7;
const BPF_NOEXIST: u64 = 1;

/// A public port, and that of a copy which stands behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub known: SocketAddrV4,
    pub copy: SocketAddrV4,
    /// The port of the machine that both lead to.
    pub port: u16,
}

/// Where another machine of the cluster comes from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tap {
    pub name: String,
    pub address: Ipv4Addr,
}

/// Somebody from outside, and the public port that he knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Caller {
    pub address: SocketAddrV4,
    pub door: SocketAddrV4,
}

/// A connection that the machine has begun, with another one of the cluster: nobody new
/// comes by its port.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Own {
    /// The other end, and by which door it knows the machine.
    pub who: Caller,
    /// The copy's end.
    pub copy: SocketAddrV4,
}

/// An ingress node, or a worker.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    /// What runs something there, if more words come after it. Nothing: it is this one.
    command: String,
    addresses: Vec<Ipv4Addr>,
}

impl Node {
    pub fn is_at(&self, address: Ipv4Addr) -> bool {
        self.addresses.contains(&address)
    }
}

/// What is to be.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Order {
    /// When this was found out, by the clock there: who has begun another
    /// connection since is not meant.
    pub since: u64,
    /// The copy was asked whom it has so long before: who has begun since then may be there
    /// by now.
    #[serde(default)]
    pub ago: u64,
    pub doors: Vec<Door>,
    /// These are with the copy.
    pub with: Vec<Caller>,
    /// Those among them that the machine has begun itself.
    #[serde(default)]
    pub own: Vec<Own>,
    /// These are not any more: the copy does not know them.
    pub gone: Vec<Caller>,
    /// New ones go to the copy as well.
    pub shared: bool,
    /// The original is not there: they go to nobody else.
    pub alone: bool,
    /// On a worker: the taps of all machines, wherever they are. The doors are the
    /// original's own ports, and whoever comes by them is one of those.
    #[serde(default)]
    pub taps: Option<Vec<Tap>>,
    /// The copy's own address: every door of the kind that leads there is meant when its
    /// doors are to be nobody's any more.
    #[serde(default)]
    pub copy: Option<Ipv4Addr>,
    /// On an ingress node: the copy's own address, to which its public ports lead.
    #[serde(default)]
    pub to: Option<Ipv4Addr>,
}

#[derive(Subcommand)]
pub enum Errand {
    /// Says which addresses the node has, if it is one of Virtax's by which
    /// somebody may come from outside, and the answers go out by it
    Is,
    /// Says what its clock says
    Now,
    /// Does what is ordered on standard input, and gives those who are with the copy
    Set,
    /// The same, for whoever knows only later what is to be: the first line says where, and as
    /// soon as everything is there this says what the clock says. The second is the order, if
    /// there is one
    Await,
    /// The copy's doors, in an order on standard input, are nobody's any more
    Forget,
    /// Who is with which copy
    Show,
}

// --- on the ingress node

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct End {
    address: [u8; 4],
    port: [u8; 2],
    pad: [u8; 2],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for End {}

impl From<SocketAddrV4> for End {
    fn from(at: SocketAddrV4) -> Self {
        Self {
            address: at.ip().octets(),
            port: at.port().to_be_bytes(),
            pad: [0; 2],
        }
    }
}

impl From<End> for SocketAddrV4 {
    fn from(end: End) -> Self {
        Self::new(end.address.into(), u16::from_be_bytes(end.port))
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct First {
    begun: u32,
    answered: u32,
    at: u64,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for First {}

/// Who, and by which door.
type CallerKey = [End; 2];

fn key(caller: &Caller) -> CallerKey {
    [caller.address.into(), caller.door.into()]
}

#[repr(C)]
#[derive(Clone, Copy)]
struct With {
    copy: End,
    begun: u32,
    ending: Ending,
    young: u8,
    here: u8,
    came: u8,
    again: u8,
    answer: u32,
    last: u64,
}

// SAFETY: plain integers without padding.
unsafe impl Pod for With {}

impl With {
    fn is_over(&self) -> bool {
        self.ending.is_over()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Share {
    alone: u32,
    copies: u32,
    doors: [End; COPIES],
}

// SAFETY: plain integers without padding.
unsafe impl Pod for Share {}

impl Share {
    fn of(alone: bool, all: &[End]) -> Self {
        let mut doors = [End::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)); COPIES];
        doors[..all.len()].copy_from_slice(all);
        Self {
            alone: alone.into(),
            copies: u32::try_from(all.len()).expect("a handful"),
            doors,
        }
    }

    fn doors(&self) -> &[End] {
        &self.doors[..COPIES.min(self.copies as usize)]
    }
}

/// The cards on which one of these programs sits.
fn cards(program: &str, at: TcAttachType) -> Result<Vec<String>> {
    let all = fs::read_dir("/sys/class/net")?.flatten();
    let all = all.filter_map(|one| one.file_name().into_string().ok());
    Ok(all.filter(|card| has(card, program, at)).collect())
}

fn has(card: &str, program: &str, at: TcAttachType) -> bool {
    let card = CString::new(card).expect("the kernel ends it so");
    let there = SchedClassifier::query_tcx(card.as_c_str(), at);
    there.is_ok_and(|(_, all)| all.iter().any(|one| one.name_as_str() == Some(program)))
}

/// Whether the machine on this tap, with this address, is led there to the copy of another
/// one, or may be when it connects to that one next.
pub fn is_led(tap: &str, address: Ipv4Addr) -> Result<bool> {
    if !PROGRAMS.iter().any(|(program, at)| has(tap, program, *at)) {
        return Ok(false);
    }
    let with = table::<CallerKey, With>(WITH)?;
    let shares = table::<End, Share>(SHARES)?;
    let mut with = with.iter().filter_map(Result::ok);
    let mut shares = shares.iter().filter_map(Result::ok);
    Ok(
        with.any(|(who, is)| who[0].address == address.octets() && !is.is_over())
            || shares.any(|(_, share)| share.copies > 0),
    )
}

/// Those by which somebody may come from outside.
fn outside() -> Result<Vec<String>> {
    if let Ok(card) = std::env::var("CLEAVE_CARD") {
        return Ok(vec![card]); // a test, without Virtax
    }
    let cards = cards(VIRTAX, TcAttachType::Ingress)?;
    ensure!(
        !cards.is_empty(),
        "this is no ingress node of Virtax's: its program {VIRTAX} is on none of the cards"
    );
    Ok(cards)
}

/// The public ports, in a list of Virtax's on the ingress node, whose answers go
/// out by the workers, and never come by here.
const BY_THE_WORKERS: &str = "VIRTAX_FROM_WOR"; // as much of its name as the kernel keeps
/// All public ports, in another one, and where they lead.
const PUBLIC: &str = "VIRTAX_PUBLIC";

/// A public port, as these lists have it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Public {
    address: [u8; 4],
    port: [u8; 2],
    protocol: u8,
    pad: u8,
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Public {}

impl From<SocketAddrV4> for Public {
    fn from(at: SocketAddrV4) -> Self {
        Self {
            address: at.ip().octets(),
            port: at.port().to_be_bytes(),
            protocol: 6, // TCP
            pad: 0,
        }
    }
}

/// Where one leads, and who may come by it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Leads {
    address: [u8; 4],
    port: [u8; 2],
    everyone: u8,
    count: u8,
    from: [[u8; 8]; 16],
}

// SAFETY: plain bytes without padding.
unsafe impl Pod for Leads {}

/// One of the lists that Virtax's program on this card goes by. Nothing: it is not there.
fn list<V: Pod>(card: &str, name: &str) -> Result<Option<HashMap<MapData, Public, V>>> {
    let card = CString::new(card)?;
    let (_, all) = SchedClassifier::query_tcx(card.as_c_str(), TcAttachType::Ingress)?;
    let ours: Vec<_> = all
        .iter()
        .filter(|one| one.name_as_str() == Some(VIRTAX))
        .collect();
    if ours.is_empty() {
        return Ok(None); // a test, without Virtax
    }
    let lists = ours
        .iter()
        .filter_map(|one| one.map_ids().ok().flatten())
        .flatten();
    for list in lists {
        let list = MapData::from_id(list)?;
        if list.info()?.name_as_str() == Some(name) {
            return Ok(Some(Map::HashMap(list).try_into()?));
        }
    }
    bail!(
        "this Virtax has no list {name} at its edge, which says by which public ports somebody \
         comes and goes: it is another version than Cleave knows"
    )
}

/// Whoever is led to a copy is not to hear it by its own port.
fn hears_answers(card: &str, doors: &[Door]) -> Result<()> {
    let Some(list) = list::<u8>(card, BY_THE_WORKERS)? else {
        return Ok(());
    };
    for door in doors {
        ensure!(
            list.get(&door.known.into(), 0).is_err(),
            "the answers from {} leave by the workers, and not by the ingress node: --edge is \
             not for it",
            door.known
        );
    }
    Ok(())
}

/// Where whoever comes by this public port gets to, as this node knows it by now. Nothing: it
/// is not Virtax that leads him.
fn leads_to(card: &str, port: SocketAddrV4) -> Result<Option<Option<SocketAddrV4>>> {
    if let Ok(place) = std::env::var("CLEAVE_PUBLIC") {
        let all = fs::read_dir(place)?.flatten(); // a test, without Virtax
        let mut all = all.filter_map(|one| fs::read_to_string(one.path()).ok());
        return Ok(Some(all.find_map(|one| {
            let (at, to) = one.split_once(' ')?;
            (at.parse() == Ok(port)).then(|| to.parse().ok())?
        })));
    }
    let Some(list) = list::<Leads>(card, PUBLIC)? else {
        return Ok(None);
    };
    let to = list.get(&port.into(), 0).ok();
    Ok(Some(to.map(|to| {
        SocketAddrV4::new(to.address.into(), u16::from_be_bytes(to.port))
    })))
}

/// The copy has had its public port for a moment only. As long as Virtax has not told this
/// node whoever is led there is refused by the node itself, or gets to the machine that had
/// the port before. Each address is served by one node. The others know neither of the two
/// ports, and nobody comes by them.
fn are_known(order: &Order) -> Result<()> {
    let Some(copy) = order.to else {
        return Ok(());
    };
    let back = table::<End, End>(BACK).ok();
    let is_led = |door: &Door| {
        let back = back.as_ref();
        back.is_some_and(|back| back.get(&door.copy.into(), 0).is_ok())
    };
    let cards = outside()?;
    for door in order.doors.iter().filter(|door| !is_led(door)) {
        let own = SocketAddrV4::new(copy, door.port);
        vx::until(TO_KNOW, Duration::from_millis(20), || {
            for card in &cards {
                let is_served = leads_to(card, door.known)? != Some(None);
                ensure!(
                    !is_served || leads_to(card, door.copy)?.is_none_or(|to| to == Some(own)),
                    "Virtax's ingress node does not know yet that {} leads to {own}",
                    door.copy
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn is(order: &Order) -> Result<Vec<Ipv4Addr>> {
    if order.taps.is_none() {
        for card in outside()? {
            hears_answers(&card, &order.doors)?;
            list::<Leads>(&card, PUBLIC)?;
        }
    }
    let all = Netlink::open()?.addresses()?;
    Ok(all.into_iter().filter_map(|one| one.own).collect())
}

/// The taps of those machines that are on this worker, if it is one: only they are led there.
fn here(order: &Order) -> Option<BTreeMap<Ipv4Addr, String>> {
    let taps = order.taps.as_ref()?.iter();
    let here = taps.filter(|tap| pins::device(&tap.name).exists());
    Some(here.map(|tap| (tap.address, tap.name.clone())).collect())
}

/// Sees to it that the lists are there, and the programs wherever one of these comes by. With
/// nothing in the lists they do nothing.
fn stand(turn: &File, taps: Option<&BTreeMap<Ipv4Addr, String>>, meant: &[&Caller]) -> Result<()> {
    let wanted: BTreeSet<String> = match taps {
        Some(taps) => {
            let theirs = meant.iter().filter_map(|one| taps.get(one.address.ip()));
            theirs.cloned().collect()
        }
        None => outside()?.into_iter().collect(),
    };
    let mut lacking = vec![];
    for (program, at) in PROGRAMS {
        let there = cards(program, at)?;
        let lack = wanted.iter().filter(|card| !there.contains(card));
        lacking.extend(lack.map(|card| (program, card, at)));
    }
    if lacking.is_empty() && MAPS.iter().all(|map| pins::pin(map).exists()) {
        return Ok(());
    }
    let mut ebpf = pins::load(turn, OBJECT, &MAPS)?;
    for (program, card, at) in lacking {
        attach(&mut ebpf, program, card, at)?;
    }
    Ok(())
}

/// The kernel takes a while to look through the programs. So that is over before anybody
/// has to wait for what is ordered.
fn awaits() -> Result<String> {
    let mut lines = io::stdin().lines();
    let mut next = || -> Result<Option<Order>> {
        let line = lines.next().transpose()?;
        line.map(|line| serde_json::from_str(&line).context("that is no order"))
            .transpose()
    };
    let first = next()?.context("nothing is ordered")?;
    {
        let turn = pins::turn()?;
        let taps = here(&first);
        let is_here = |one: &&Caller| taps.iter().any(|taps| taps.contains_key(one.address.ip()));
        let meant: Vec<&Caller> = first.with.iter().filter(is_here).collect();
        if taps.is_none() || !meant.is_empty() {
            stand(&turn, taps.as_ref(), &meant)?;
        }
    }
    let since = pins::now();
    say!("{since}");
    match next() {
        Ok(Some(order)) => Ok(serde_json::to_string(&set(&Order { since, ..order })?)?),
        // It has been given up, or whoever was to say it is no more. What nobody needs goes.
        _ => forget(&Order::default()).map(|()| "null".to_owned()),
    }
}

fn set(order: &Order) -> Result<Vec<Caller>> {
    are_known(order)?;
    let turn = pins::turn()?;
    let taps = here(order);
    let is_here = |caller: &Caller| {
        let taps = taps.as_ref();
        taps.is_none_or(|taps| taps.contains_key(caller.address.ip()))
    };
    let meant: Vec<&Caller> = order.with.iter().filter(|one| is_here(one)).collect();
    if taps.is_some() && meant.is_empty() && !pins::pin(BACK).exists() {
        return Ok(vec![]); // there is nobody, and nobody has been
    }
    stand(&turn, taps.as_ref(), &meant)?;
    let mut back = table::<End, End>(BACK)?;
    for door in &order.doors {
        back.insert(&door.copy.into(), &door.known.into(), 0)?;
    }
    let mut own = table::<CallerKey, End>(OWN)?;
    for one in order.own.iter().filter(|one| meant.contains(&&one.who)) {
        let known = End::from(one.who.door);
        own.insert(&[one.who.address.into(), one.copy.into()], &known, 0)?;
        back.insert(&one.copy.into(), &known, 0)?;
    }
    let mut with = table::<CallerKey, With>(WITH)?;
    let copy = |caller: &Caller| {
        let own = order.own.iter().find(|one| one.who == *caller);
        let own = own.map(|one| one.copy);
        own.or_else(|| {
            let mut doors = order.doors.iter();
            let door = doors.find(|door| door.known == caller.door);
            door.map(|door| door.copy)
        })
    };
    let is_ours = |with: &With| {
        order.copy == Some(with.copy.address.into())
            || order.doors.iter().any(|door| with.copy == door.copy.into())
    };
    let first = table::<CallerKey, First>(FIRST)?;
    let begun_since = |caller| {
        let first = first.get(&key(caller), 0);
        first.is_ok_and(|first| first.at > order.since)
    };
    for caller in meant.into_iter().filter(|one| !begun_since(one)) {
        let copy = copy(caller).context("somebody has come by another door")?;
        let is = With {
            copy: copy.into(),
            begun: 0,
            ending: Ending::default(),
            young: 0,
            here: 0,
            came: 0,
            again: 0,
            answer: 0,
            last: 0,
        };
        // Or else he is known already, and by now perhaps somewhere else.
        if let Err(error) = with.insert(&key(caller), &is, BPF_NOEXIST)
            && with.get(&key(caller), 0).is_err()
        {
            return Err(error.into());
        }
    }
    let now = pins::now();
    let asked = order.since.saturating_sub(order.ago);
    let all: Vec<(CallerKey, With)> = with.iter().filter_map(Result::ok).collect();
    let mut left = vec![];
    for (who, is) in all.into_iter().filter(|(_, is)| is_ours(is)) {
        let caller = Caller {
            address: who[0].into(),
            door: who[1].into(),
        };
        let is_done = |is: &With| {
            let is_old = u128::from(now.saturating_sub(is.last)) > LAST_WORDS.as_nanos();
            let is_gone = is.last <= asked && order.gone.contains(&caller);
            is.is_over() && is_old || is_gone
        };
        // By the same port he may have begun another one since all of them were read.
        if is_done(&is) && with.get(&who, 0).is_ok_and(|is| is_done(&is)) {
            let _ = with.remove(&who);
            let _ = own.remove(&[who[0], is.copy]);
        } else if !is.is_over() && is_here(&caller) {
            left.push(caller);
        }
    }

    let mut shares = table::<End, Share>(SHARES)?;
    for door in &order.doors {
        share(&mut shares, &back, door, order.shared, order.alone)?;
    }
    Ok(left)
}

/// Whether new ones go to this copy as well. What was said of others stays, and whether the
/// original is there says one of those to whom they go.
fn share(
    shares: &mut HashMap<MapData, End, Share>,
    back: &HashMap<MapData, End, End>,
    door: &Door,
    shared: bool,
    alone: bool,
) -> Result<()> {
    let known = End::from(door.known);
    let before = shares.get(&known, 0).ok();
    let mut all = before.map(|one| one.doors().to_vec()).unwrap_or_default();
    all.retain(|one| *one != door.copy.into());
    let alone = match before {
        Some(before) if !shared && !all.is_empty() => before.alone != 0,
        _ => alone,
    };
    if shared {
        ensure!(
            all.len() < COPIES,
            "{} is shared with {COPIES} copies already",
            door.known
        );
        all.push(door.copy.into());
    }
    if back
        .iter()
        .filter_map(Result::ok)
        .any(|(_, one)| one == known)
    {
        shares.insert(&known, &Share::of(alone, &all), 0)?;
    } else if before.is_some() {
        shares.remove(&known)?;
    }
    Ok(())
}

fn forget(order: &Order) -> Result<()> {
    let _turn = pins::turn()?;
    let Ok(mut back) = table::<End, End>(BACK) else {
        return Ok(()); // it has been done
    };
    let mut shares = table::<End, Share>(SHARES)?;
    let mut with = table::<CallerKey, With>(WITH)?;
    let others = back.iter().filter_map(Result::ok);
    let others = others.filter(|(own, _)| {
        order
            .copy
            .is_some_and(|copy| SocketAddrV4::from(*own).ip() == &copy)
    });
    let others: Vec<Door> = others
        .map(|(copy, known)| Door {
            known: known.into(),
            copy: copy.into(),
            port: 0,
        })
        .collect();
    let mut own = table::<CallerKey, End>(OWN)?;
    let all: Vec<CallerKey> = own.keys().filter_map(Result::ok).collect();
    for one in all {
        if order.copy == Some(one[1].address.into()) {
            let _ = own.remove(&one);
        }
    }
    for door in order.doors.iter().chain(&others) {
        let _ = back.remove(&door.copy.into());
        let alone = shares.get(&door.known.into(), 0);
        let alone = alone.is_ok_and(|share| share.alone != 0);
        share(&mut shares, &back, door, false, alone)?;
        let all: Vec<(CallerKey, With)> = with.iter().filter_map(Result::ok).collect();
        for (who, _) in all.iter().filter(|(_, is)| is.copy == door.copy.into()) {
            let _ = with.remove(who);
        }
    }
    if back.keys().next().is_none() {
        // The programs first: one that was left alone would go on by lists that
        // nobody finds any more.
        let all: Vec<_> = fs::read_dir(pins::PINS)?.flatten().collect();
        let is_program = |name: &str| {
            let mut all = PROGRAMS.iter();
            all.any(|(one, _)| name.ends_with(&format!("-{one}")))
        };
        let is_list = |name: &str| MAPS.contains(&name);
        for is_meant in [&is_program as &dyn Fn(&str) -> bool, &is_list] {
            for entry in &all {
                if is_meant(&entry.file_name().to_string_lossy()) {
                    fs::remove_file(entry.path())?;
                }
            }
        }
    }
    Ok(())
}

fn show() -> Result<()> {
    // Whoever makes the lists makes one after the other.
    let _turn = pins::turn()?;
    let Ok(back) = table::<End, End>(BACK) else {
        say!("nobody is led anywhere from here");
        return Ok(());
    };
    let shares = table::<End, Share>(SHARES)?;
    let with = table::<CallerKey, With>(WITH)?;
    let with: Vec<(CallerKey, With)> = with.iter().filter_map(Result::ok).collect();
    for (copy, known) in back.iter().filter_map(Result::ok) {
        let all = with
            .iter()
            .filter(|(_, is)| is.copy == copy && !is.is_over());
        let new = match shares.get(&known, 0) {
            Ok(share) if share.doors().contains(&copy) && share.alone != 0 => "all new ones",
            Ok(share) if share.doors().contains(&copy) => "a part of the new ones",
            _ => "nobody new",
        };
        say!(
            "{}: {} are led to {}, and {new}",
            SocketAddrV4::from(known),
            all.count(),
            SocketAddrV4::from(copy)
        );
    }
    Ok(())
}

fn ordered() -> Result<Order> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    serde_json::from_str(&text).context("that is no order")
}

pub fn run(errand: &Errand) -> Result<String> {
    match errand {
        Errand::Is => Ok(serde_json::to_string(&is(&ordered()?)?)?),
        Errand::Now => Ok(pins::now().to_string()),
        Errand::Set => Ok(serde_json::to_string(&set(&ordered()?)?)?),
        Errand::Await => awaits(),
        Errand::Forget => forget(&ordered()?).map(|()| "null".to_owned()),
        Errand::Show => show().map(|()| String::new()),
    }
}

// --- on the worker

/// Has a command run on a node, and gives what it says. One that does not answer keeps
/// nobody waiting for ever.
fn on(node: &str, words: &str, input: impl Into<Stdio>, begins: impl FnOnce()) -> Result<Vec<u8>> {
    let mut command = Command::new("sh");
    command.args(["-c", &format!("exec timeout 30 {node} {words}")]);
    let done = vx::output_from(command.stdin(input), begins)?;
    ensure!(
        done.status.success(),
        "{node}: {}",
        String::from_utf8_lossy(&done.stderr).trim()
    );
    Ok(done.stdout)
}

fn tell<T: for<'a> Deserialize<'a>>(node: &str, what: &str, order: &Order) -> Result<T> {
    said(node, what, &serde_json::to_string(order)?)
}

/// The words that have this program do something there.
fn does(node: &str, what: &str) -> String {
    let place = match node {
        // Another version may be where this one was: this is still the same.
        "" => format!("/proc/{}/exe", std::process::id()),
        _ => PLACE.to_owned(),
    };
    format!("{place} edge {what}")
}

fn said<T: for<'a> Deserialize<'a>>(node: &str, what: &str, order: &str) -> Result<T> {
    let said = on(node, &does(node, what), vx::file(order)?, || ())?;
    serde_json::from_slice(&said).with_context(|| format!("{node} answers something else"))
}

/// Somebody on each of the nodes who waits for an order, and has everything there by then. To
/// reach them takes much longer than to do it.
pub struct Ready(Vec<Awaits>);

struct Awaits {
    order: PipeWriter,
    is_there: Receiver<()>,
    done: JoinHandle<Result<Vec<u8>>>,
}

/// Has them begin. The order says for whom, on a worker.
pub fn ready(nodes: &[Node], order: &Order) -> Result<Ready> {
    let first = serde_json::to_string(order)? + "\n";
    let mut all = Ready(vec![]);
    for node in nodes {
        let (reads, writes) = io::pipe()?;
        let (says, is_there) = mpsc::channel();
        let node = node.command.clone();
        // It ends when this thread does.
        let done = thread::spawn(move || {
            let words = does(&node, "await");
            on(&node, &words, reads, move || {
                let _ = says.send(()); // or nobody wants to know any more
            })
        });
        all.0.push(Awaits {
            order: writes,
            is_there,
            done,
        });
    }
    for one in &mut all.0 {
        one.order.write_all(first.as_bytes())?;
    }
    Ok(all)
}

impl Ready {
    /// Once all of them wait. An order may only be made of what is found out after that.
    pub fn is_there(&self) -> Result<()> {
        for one in &self.0 {
            let is_there = one.is_there.recv();
            is_there.context("somebody does not wait for an order there")?;
        }
        Ok(())
    }

    /// Now they are to do it.
    pub fn tell(&mut self, order: &Order) -> Result<()> {
        let order = serde_json::to_string(order)? + "\n";
        for one in &mut self.0 {
            one.order.write_all(order.as_bytes())?;
        }
        Ok(())
    }

    /// Those who are with the copy, once it is done.
    pub fn told(mut self) -> Result<Vec<Caller>> {
        let mut all = vec![];
        for one in mem::take(&mut self.0) {
            drop(one.order);
            let said = one.done.join().expect("no panic")?;
            let said = said.splitn(2, |one| *one == b'\n').nth(1);
            all.extend(serde_json::from_slice::<Vec<Caller>>(
                said.unwrap_or_default(),
            )?);
        }
        Ok(all)
    }
}

impl Drop for Ready {
    /// Nothing is to be done, and they take away what they have brought.
    fn drop(&mut self) {
        let all: Vec<_> = self.0.drain(..).map(|one| one.done).collect();
        let until = Instant::now() + TO_LEAVE;
        while !all.iter().all(JoinHandle::is_finished) && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Brings this program to a node, and looks whether it can do its work there.
fn bring_to(command: &str, order: &Order) -> Result<Node> {
    if !command.is_empty() {
        let program = File::open("/proc/self/exe")?;
        let words = format!("install -D -m 755 /dev/stdin {PLACE}");
        on(command, &words, program, || ())
            .with_context(|| format!("bringing cleave to where `{command}` leads"))?;
    }
    Ok(Node {
        command: command.to_owned(),
        addresses: tell(command, "is", order)?,
    })
}

/// The workers on which other machines are led to the copy: this one, and those to which
/// these commands lead.
pub fn workers(commands: &[String]) -> Result<Vec<Node>> {
    let order = Order {
        taps: Some(vec![]),
        ..Order::default()
    };
    let all = [String::new()].into_iter().chain(commands.iter().cloned());
    all.map(|one| bring_to(&one, &order)).collect()
}

/// Brings this program to the ingress nodes, and looks whether they are all that
/// the cluster has, and whether it can do its work there for these public ports.
pub fn bring(commands: &[String], known: &[SocketAddrV4]) -> Result<Vec<Node>> {
    let doors = known.iter().map(|known| Door {
        known: *known,
        copy: *known,
        port: 0,
    });
    let order = Order {
        doors: doors.collect(),
        ..Order::default()
    };
    let nodes = commands.iter().map(|one| bring_to(one, &order));
    let nodes: Vec<Node> = nodes.collect::<Result<_>>()?;
    for one in vx::nodes()?.iter().filter(|one| one.is_ingress) {
        ensure!(
            nodes.iter().any(|node| node.is_at(one.address)),
            "those from outside may come by {} as well: --edge has to be given for it, too",
            one.name
        );
    }
    Ok(nodes)
}

/// Tells all of them, and gives what they say. One that the cluster does not have
/// any more is not needed for anything.
fn all<T>(nodes: &[Node], tell: impl Fn(usize, &str) -> Result<T>) -> Result<Vec<Option<T>>> {
    let said = nodes.iter().enumerate();
    let said: Vec<_> = said.map(|(at, node)| tell(at, &node.command)).collect();
    let mut all = vec![];
    for (node, said) in nodes.iter().zip(said) {
        all.push(match said {
            Ok(said) => Some(said),
            Err(error) => {
                if vx::nodes()?.iter().any(|one| node.is_at(one.address)) {
                    return Err(error);
                }
                None
            }
        });
    }
    Ok(all)
}

/// What their clocks say, for an order that is made after this.
pub fn now(nodes: &[Node]) -> Result<Vec<Option<u64>>> {
    all(nodes, |_, node| tell(node, "now", &Order::default()))
}

/// Says what is to be, everywhere. Gives those who are with the copy.
pub fn order(nodes: &[Node], since: &[Option<u64>], mut order: Order) -> Result<Vec<Caller>> {
    let orders = nodes.iter().zip(since).map(|(_, since)| {
        order.since = since.unwrap_or_default();
        serde_json::to_string(&order)
    });
    let orders: Vec<String> = orders.collect::<Result<_, _>>()?;
    let said = all(nodes, |at, node| said(node, "set", &orders[at]))?;
    Ok(said
        .into_iter()
        .flatten()
        .flat_map(|one: Vec<Caller>| one)
        .collect())
}

pub fn leave(nodes: &[Node], order: &Order) -> Result<()> {
    all(nodes, |_, node| tell::<()>(node, "forget", order))?;
    Ok(())
}
