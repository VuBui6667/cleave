//! The clients of a machine that divides, seen from inside it and from inside
//! its copy. Which program they speak with does not matter: only the kernel is
//! asked, and nothing is changed but that a connection which the other machine
//! has is over in this one.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::fmt;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};

use crate::far;
use crate::files::Written;
use crate::netlink::Netlink;
use crate::sockets::{self, Last, Open};
use crate::valve::Flow;

const TICK: Duration = Duration::from_millis(2);
/// With which of its addresses the machine asks others who they are.
const ARP_ANNOUNCE: &str = "/proc/sys/net/ipv4/conf/all/arp_announce";
/// How long a program may take to accept a connection that it finds waiting.
const TO_ACCEPT: Duration = Duration::from_secs(10);
/// The machine's first process, in whose network everybody is.
const FIRST: u32 = 1;
/// The same while everybody waits for it.
const TO_TAKE: Duration = Duration::from_secs(1);
/// Who leaves: written in the original, and so in the copy as well.
const LEAVE: &str = "leave";
/// The same once they have left. Whoever comes by the same port later is another.
const LEFT: &str = "left";
/// In the copy: who stays, and waited at the door when it was made.
const REST: &str = "rest";
/// In the copy: who may come directly.
pub const DIRECT: &str = "direct";
/// The addresses of the cluster's machines, where everybody leaves: what this one has
/// with them goes along, whoever has begun it.
pub const OURS: &str = "ours";
/// Which connections that is.
const GIVEN: &str = "given";
/// How long the other end has to hear that such a connection is over.
const TO_PART: Duration = Duration::from_secs(2);
/// How long whoever may come directly has to do so.
const TO_COME: Duration = Duration::from_secs(4);
/// How long after a question he is looked at again.
const TO_ANSWER: Duration = Duration::from_millis(200);
/// How long it may take at most until it is decided whether a copy has its clients.
const TO_BE_DECIDED: Duration = Duration::from_secs(600);
/// How often somebody is asked something meanwhile, and how many of them.
const NOW_AND_THEN: Duration = Duration::from_millis(250);
const A_FEW: usize = 8;
/// The addresses of which all connections leave.
const HOMES: &str = "homes";
/// Written in the original just before it is copied: whatever is newer in the copy was written there.
const MARK: &str = "mark";
/// How much each server had written when they were looked at for the first time, by its number.
const LOOKED: &str = "looked";
/// What was found at the second look: who has written something, and below that what is new.
const FOUND: &str = "found";
/// How an errand goes before whatever else the machine has to do.
pub const FIRST_OF_ALL: libc::c_int = -20;
/// How long all files are looked at, while nobody is held, and in a copy that nobody needs any more.
const TO_LOOK: Duration = Duration::from_secs(5);
pub const TO_LOOK_LONG: Duration = Duration::from_secs(40);
/// Since when the machine runs that was asked who leaves, as its kernel names that. A copy
/// has it from the original.
const BOOT: &str = "boot";
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
/// The ports that nobody gets who does not ask for one, and what they were before.
const RESERVED_PORTS: &str = "/proc/sys/net/ipv4/ip_local_reserved_ports";
const RESERVED: &str = "reserved";

#[derive(Subcommand)]
pub enum Errand {
    /// The machine's address a second time, where a copy keeps it
    Keep {
        address: Ipv4Addr,
        /// Where the program of this split is
        place: PathBuf,
    },
    /// That address no more, unless another split needs it
    Release { address: Ipv4Addr, place: PathBuf },
    /// Which of the clients leave, what their servers write, and to whom they
    /// speak themselves
    Choose {
        place: PathBuf,
        #[command(flatten)]
        doors: At,
        #[command(flatten)]
        who: Who,
    },
    /// Who was the last to say something on each connection of the servers, as far
    /// as this kernel can tell
    Talks {
        #[command(flatten)]
        doors: At,
    },
    /// All that leave, once nobody new comes from their addresses: some may have
    /// come since they were chosen
    Again {
        place: PathBuf,
        #[command(flatten)]
        doors: At,
        /// Nobody new comes from anywhere, and everybody leaves
        #[arg(long)]
        all: bool,
    },
    /// In the copy, once it has its address: everybody else's connections are
    /// over. Gives how many clients it has, and how many connections beside them
    Take {
        place: PathBuf,
        #[arg(long)]
        address: Ipv4Addr,
        /// The copy's own address
        #[arg(long)]
        own: Ipv4Addr,
        /// In seconds
        #[arg(long)]
        patience: u64,
        /// No fence is around it: it says nothing by its own address yet
        #[arg(long)]
        hushed: bool,
    },
    /// In the copy: from now on it may say something by its own address
    Speak {
        /// The copy's own address
        #[arg(long)]
        own: Ipv4Addr,
        /// Once somebody has come to it, by the ways that were opened from here
        #[arg(long, value_name = "PLACE")]
        once_heard: Option<PathBuf>,
        /// The machine's address, with that
        #[arg(long)]
        address: Option<Ipv4Addr>,
    },
    /// Whether the machine's kernel takes the far end of the ways to a copy
    CanGoFar,
    /// In the copy: it answers by the far way, which leads to it wherever it is
    GoFar {
        place: PathBuf,
        #[arg(long)]
        address: Ipv4Addr,
        /// The copy's own address
        #[arg(long)]
        own: Ipv4Addr,
        /// It says nothing by that yet, and will once somebody has come, whoever is left to say so
        #[arg(long)]
        hushed: bool,
    },
    /// In the copy: those of a list may come directly from now on, by its own
    /// address
    MayBeDirect { place: PathBuf },
    /// In the copy: whoever of them says nothing is asked something, so that he
    /// comes. Gives those who have not come directly yet
    AreDirect {
        place: PathBuf,
        /// They are asked, and nobody is waited for
        #[arg(long)]
        once: bool,
    },
    /// In the copy: those as well that nobody had accepted by then
    Rest { place: PathBuf },
    /// In the original: the connections of those who have left are over. Gives
    /// the addresses of those who are still there
    Leave {
        place: PathBuf,
        #[command(flatten)]
        doors: At,
    },
    /// In the copy: the connections that it has, and which of them have only begun,
    /// or null if it has started again since it was given them
    Still {
        #[command(flatten)]
        doors: At,
        /// By this address of its own as well
        #[arg(long)]
        own: Option<Ipv4Addr>,
        /// By the machine's address only those who may come directly, as the ways
        /// say that were opened from here
        #[arg(long, value_name = "PLACE")]
        direct: Option<PathBuf>,
        /// Those as well that it was given beside its clients
        #[arg(long, value_name = "PLACE")]
        given: Option<PathBuf>,
        /// Not those who have left from here
        #[arg(long, value_name = "PLACE")]
        but: Option<PathBuf>,
        /// By these other ports as well
        #[arg(long, value_name = "PORT", value_delimiter = ',')]
        beside: Vec<u16>,
    },
    /// In the copy, before it goes: what it was given beside its clients is over, and
    /// the other end hears it
    Part {
        place: PathBuf,
        /// And all that it has by this address of its own, which its server has begun since
        #[arg(long)]
        own: Option<Ipv4Addr>,
        /// In the original: nobody hears it from there
        #[arg(long)]
        at_once: bool,
    },
    /// In the copy, before it goes: the files that were written there, and that the original does
    /// not have
    Wrote { place: PathBuf },
    /// In the copy: all the connections that it has are over
    Close {
        #[command(flatten)]
        doors: At,
        /// By this address of its own as well
        #[arg(long)]
        own: Option<Ipv4Addr>,
    },
}

/// Where those come who are divided.
#[derive(Args)]
pub struct At {
    /// The machine's address
    #[arg(long)]
    address: Ipv4Addr,
    #[arg(long, required = true, value_delimiter = ',')]
    port: Vec<u16>,
}

/// So many of so many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    of_each: usize,
    take: usize,
}

impl FromStr for Part {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (take, of_each) = text.split_once('/').context("a part is like 1/2 or 2/3")?;
        let part = Self {
            take: take.parse()?,
            of_each: of_each.parse()?,
        };
        ensure!(
            part.take > 0 && part.take <= part.of_each,
            "a part is more than nothing and not more than all: 1/2, 2/3 or 1/1"
        );
        Ok(part)
    }
}

impl fmt::Display for Part {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}/{}", self.take, self.of_each)
    }
}

impl Part {
    /// Evenly among all of them.
    fn takes(self, at: usize) -> bool {
        (at + 1) * self.take / self.of_each > at * self.take / self.of_each
    }
}

/// A client: all connections from an address, or one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    address: Ipv4Addr,
    port: Option<u16>,
}

impl FromStr for Peer {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (address, port) = match text.split_once(':') {
            Some((address, port)) => (address, Some(port.parse()?)),
            None => (text, None),
        };
        Ok(Self {
            address: address.parse()?,
            port,
        })
    }
}

impl fmt::Display for Peer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.port {
            Some(port) => write!(out, "{}:{port}", self.address),
            None => write!(out, "{}", self.address),
        }
    }
}

#[derive(Clone, Debug, Args)]
pub struct Who {
    /// How many of the clients that are connected leave, and that new ones go to
    /// both machines from then on
    #[arg(long, value_name = "PART", default_value = "1/2")]
    pub take: Part,
    /// Only this client leaves, or these: ADDRESS:PORT is one connection, and
    /// ADDRESS all from there, those that come later as well. All others go to
    /// the original
    #[arg(long, value_name = "CLIENT", conflicts_with = "take")]
    pub peer: Vec<Peer>,
    /// All connections from one address stay together, now and later: for
    /// servers that know their clients from one connection to the next
    #[arg(long, conflicts_with = "peer")]
    pub together: bool,
}

impl Who {
    /// The connections that leave, and the addresses of which all do.
    fn choose(&self, all: &BTreeSet<Flow>) -> (Vec<Flow>, Vec<Ipv4Addr>) {
        let homes: BTreeSet<Ipv4Addr> = if self.together {
            let all: BTreeSet<Ipv4Addr> = all.iter().map(|flow| *flow.peer.ip()).collect();
            let all = all.into_iter().enumerate();
            let meant = all.filter(|(at, _)| self.take.takes(*at));
            meant.map(|(_, address)| address).collect()
        } else {
            let whole = self.peer.iter().filter(|one| one.port.is_none());
            whole.map(|one| one.address).collect()
        };
        let one_by_one = !self.together && self.peer.is_empty();
        let is_meant = |(at, flow): &(usize, &Flow)| {
            homes.contains(flow.peer.ip())
                || one_by_one && self.take.takes(*at)
                || self
                    .peer
                    .iter()
                    .any(|one| one.address == *flow.peer.ip() && one.port == Some(flow.peer.port()))
        };
        let chosen = all.iter().enumerate().filter(is_meant);
        let chosen = chosen.map(|(_, flow)| *flow).collect();
        (chosen, homes.into_iter().collect())
    }
}

/// A program that serves clients who leave.
#[derive(Debug, Serialize, Deserialize)]
pub struct Server {
    pub process: u32,
    pub name: String,
    /// Files that it has open to write anywhere in them.
    pub writes: Vec<String>,
    /// Files that it only adds to.
    pub adds: Vec<String>,
    /// To whom it speaks as a client.
    pub asks: Vec<String>,
    /// The same, where that goes along when everybody leaves.
    #[serde(default)]
    pub keeps: Vec<String>,
}

/// What the system notes of itself is each machine's own in any case: files in
/// here do not count when it is asked who else writes.
const OF_THE_SYSTEM: [&str; 3] = ["/var/log/journal/", "/run/", "/sys/"];

#[derive(Debug, Serialize, Deserialize)]
pub struct Chosen {
    /// How many there are, with those that stay.
    pub all: usize,
    pub leave: Vec<Flow>,
    /// The addresses whose connections all leave, and later ones as well.
    pub homes: Vec<Ipv4Addr>,
    pub servers: Vec<Server>,
    /// Whoever comes by another address of the machine's is served as well.
    pub anywhere: bool,
    /// The other ports on which somebody listens.
    pub beside: Vec<u16>,
    /// Who is connected by one of these.
    pub elsewhere: Vec<Flow>,
    /// Other programs of the machine that have files open to write anywhere in
    /// them.
    pub others: BTreeSet<String>,
    pub hops: Hops,
}

/// By which hardware address the machine reaches others, as its kernel knows that. A client and
/// his server may both be silent from before the hold until the copy has something to say to him,
/// and nobody has seen by then where that has to go.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Hops {
    /// Each network and its mask, and who leads there, or nobody if it is here. The first that
    /// fits is the right one.
    ways: Vec<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>,
    near: BTreeMap<Ipv4Addr, [u8; 6]>,
}

impl Hops {
    fn of(process: u32) -> Self {
        let read = |what: &str| fs::read_to_string(format!("/proc/{process}/net/{what}"));
        let (ways, near) = (read("route"), read("arp"));
        Self::read(&ways.unwrap_or_default(), &near.unwrap_or_default())
    }

    /// From how the kernel writes them.
    fn read(ways: &str, near: &str) -> Self {
        const IS_UP: u32 = 1;
        const IS_REFUSED: u32 = 0x200;
        const IS_KNOWN: u32 = 2;
        let address = |text: &str| Some(u32::from_str_radix(text, 16).ok()?.to_ne_bytes().into());
        let way = |line: &str| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let flags = u32::from_str_radix(words.get(3)?, 16).ok()?;
            let metric: u32 = words.get(6)?.parse().ok()?;
            let mask: Ipv4Addr = address(words.get(7)?)?;
            let way = (address(words[1])?, mask, address(words[2])?);
            let is_one = flags & IS_UP != 0 && flags & IS_REFUSED == 0 && words[0] != "lo";
            is_one.then_some((Reverse(u32::from(mask)), metric, way))
        };
        let neighbour = |line: &str| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let flags = u32::from_str_radix(words.get(2)?.strip_prefix("0x")?, 16).ok()?;
            let parts = words.get(3)?.split(':');
            let parts: Vec<u8> = parts.flat_map(|one| u8::from_str_radix(one, 16)).collect();
            let hardware: [u8; 6] = parts.try_into().ok()?;
            let is_known = flags & IS_KNOWN != 0 && hardware != [0; 6];
            is_known.then_some((words[0].parse().ok()?, hardware))
        };
        let mut ways: Vec<_> = ways.lines().filter_map(way).collect();
        ways.sort();
        Self {
            ways: ways.into_iter().map(|(.., way)| way).collect(),
            near: near.lines().filter_map(neighbour).collect(),
        }
    }

    pub fn to(&self, other: Ipv4Addr) -> Option<[u8; 6]> {
        let fits = |(net, mask, _): &&(Ipv4Addr, Ipv4Addr, Ipv4Addr)| other & *mask == *net;
        let (.., by) = self.ways.iter().find(fits)?;
        let next = if by.is_unspecified() { &other } else { by };
        self.near.get(next).copied()
    }
}

/// The connections by the machine's address, except of the machine with itself.
fn connections(address: Ipv4Addr) -> Result<Vec<Open>> {
    let own = sockets::network(FIRST).context("the machine's first process has no network")?;
    let mut all = sockets::open(|network, remote| network == own && remote != address);
    all.retain(|one| *one.flow.machine.ip() == address);
    Ok(all)
}

/// The same by any of these, of those that the machine has begun, and nobody has answered yet.
fn unanswered(by: &HashSet<Ipv4Addr>) -> Result<Vec<Open>> {
    let own = sockets::network(FIRST).context("the machine's first process has no network")?;
    let mut all = sockets::unanswered(|network, remote| network == own && !by.contains(&remote));
    all.retain(|one| by.contains(one.flow.machine.ip()));
    Ok(all)
}

fn read(place: &Path, what: &str) -> Result<HashSet<Flow>> {
    let text = fs::read_to_string(place.join(what)).context("nobody has been chosen")?;
    text.split_whitespace().map(str::parse).collect()
}

fn boot() -> String {
    fs::read_to_string(BOOT_ID).unwrap_or_default()
}

/// Whether the machine has started again since it was asked who leaves. Then none of them is
/// here any more, and what was written down of them may be missing, or cut off: its worker
/// may have lost its power.
fn has_forgotten(place: &Path) -> bool {
    fs::read_to_string(place.join(BOOT)).ok() != Some(boot())
}

/// The machines of the cluster, if everybody leaves.
fn ours(place: &Path) -> HashSet<Ipv4Addr> {
    let text = fs::read_to_string(place.join(OURS)).unwrap_or_default();
    text.split_whitespace().flat_map(str::parse).collect()
}

fn write<'a>(place: &Path, what: &str, flows: impl IntoIterator<Item = &'a Flow>) -> Result<()> {
    let flows: Vec<String> = flows.into_iter().map(Flow::to_string).collect();
    fs::write(place.join(what), flows.join("\n"))?;
    Ok(())
}

/// Ends connections that the other machine has, and gives those of which that is
/// not certain: their holder has let go of them himself, or holds something else
/// by that number now.
fn end<'a>(all: impl IntoIterator<Item = &'a Open>) -> Vec<Flow> {
    let failed = all.into_iter().filter(|one| one.leave().is_err());
    failed.map(|one| one.flow).collect()
}

/// Ends connections, those as well that go from one process to another just now.
fn end_all(mut all: Vec<Open>, find: impl Fn() -> Result<Vec<Open>>) -> Result<()> {
    let until = Instant::now() + TO_TAKE;
    loop {
        let again = end(&all);
        if again.is_empty() || Instant::now() > until {
            return Ok(());
        }
        thread::sleep(TICK);
        all = find()?;
        all.retain(|one| again.contains(&one.flow));
    }
}

impl Server {
    fn of(process: u32, all: &[Open], doors: &BTreeSet<u16>, ours: &HashSet<Ipv4Addr>) -> Self {
        let name = fs::read_to_string(format!("/proc/{process}/comm")).unwrap_or_default();
        let asks = all.iter().filter(|one| one.holders.contains(&process));
        let asks = asks.filter(|one| !doors.contains(&one.flow.machine.port()));
        let (keeps, asks): (Vec<&Open>, Vec<_>) =
            asks.partition(|one| ours.contains(one.flow.peer.ip()));
        let names = |all: Vec<&Open>| all.iter().map(|one| one.flow.peer.to_string()).collect();
        let mut server = Self {
            process,
            name: name.trim().to_owned(),
            writes: vec![],
            adds: vec![],
            asks: names(asks),
            keeps: names(keeps),
        };
        let files = fs::read_dir(format!("/proc/{process}/fd"));
        for file in files.into_iter().flatten().flatten() {
            let number = file.file_name().to_string_lossy().into_owned();
            let info = format!("/proc/{process}/fdinfo/{number}");
            let (Ok(is), Ok(path)) = (file.path().metadata(), fs::read_link(file.path())) else {
                continue; // closed meanwhile
            };
            let path = path.to_string_lossy().into_owned();
            // One without a name is nobody else's, and each has its own.
            if !is.is_file() || path.ends_with(" (deleted)") || path.starts_with("/memfd:") {
                continue;
            }
            if is_written(&info) {
                // The first three were there before the server, and are its log.
                let is_log = number.parse::<u32>().is_ok_and(|number| number < 3);
                let of = if is_log || only_adds(&info) {
                    &mut server.adds
                } else {
                    &mut server.writes
                };
                of.push(path);
            }
        }
        let maps = fs::read_to_string(format!("/proc/{process}/maps")).unwrap_or_default();
        for path in mapped(&maps) {
            let is = fs::metadata(format!("/proc/{process}/root{path}"));
            if is.map_or(true, |is| is.is_file()) {
                server.writes.push(path.to_owned());
            }
        }
        for all in [
            &mut server.writes,
            &mut server.adds,
            &mut server.asks,
            &mut server.keeps,
        ] {
            all.sort_unstable();
            all.dedup();
        }
        server
    }
}

/// The files that a program writes by writing to its memory: it may have closed
/// them long ago. Not what is only memory itself, nor what a Java machine counts
/// there about itself.
fn mapped(maps: &str) -> impl Iterator<Item = &str> {
    maps.lines().filter_map(|line| {
        // From where to where, how, the offset, the device, the file's number and
        // its name.
        let mut words = line.splitn(6, ' ');
        let how = words.nth(1)?;
        let path = words.nth(3)?.trim_start();
        let is_written = how.starts_with("rw") && how.ends_with('s');
        let is_memory = ["/dev/", "/memfd:"].iter().any(|of| path.starts_with(of));
        let is_file = path.starts_with('/') && !path.ends_with(" (deleted)") && !is_memory;
        (is_written && is_file && !path.contains("/hsperfdata_")).then_some(path)
    })
}

/// Whether an open file is open for writing.
fn is_written(info: &str) -> bool {
    let info = fs::read_to_string(info).unwrap_or_default();
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    let flags = flags.and_then(|flags| i32::from_str_radix(flags.trim(), 8).ok());
    flags.is_some_and(|flags| flags & libc::O_ACCMODE != libc::O_RDONLY)
}

fn only_adds(info: &str) -> bool {
    let info = fs::read_to_string(info).unwrap_or_default();
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    let flags = flags.and_then(|flags| i32::from_str_radix(flags.trim(), 8).ok());
    flags.is_some_and(|flags| flags & libc::O_APPEND != 0)
}

impl At {
    /// Whether it is by one of these that somebody has come.
    fn leads(&self, flow: &Flow) -> bool {
        *flow.machine.ip() == self.address && self.port.contains(&flow.machine.port())
    }

    /// Those who are there, less those of whom nobody has taken notice yet.
    fn clients(&self) -> Result<Vec<Open>> {
        let mut all = connections(self.address)?;
        all.retain(|one| self.leads(&one.flow));
        Ok(all)
    }

    /// These doors, and some others.
    fn and_by(&self, beside: &[u16]) -> Self {
        Self {
            address: self.address,
            port: [&self.port, beside].concat(),
        }
    }

    /// The same doors at this address of the machine's, too.
    fn and(&self, own: Option<Ipv4Addr>) -> impl Iterator<Item = Self> {
        let all = [Some(self.address), own].into_iter().flatten();
        all.map(|address| Self {
            address,
            port: self.port.clone(),
        })
    }
}

fn choose(place: &Path, at: &At, who: &Who) -> Result<Chosen> {
    let doors = sockets::doors(FIRST);
    if let Some(port) = at.port.iter().find(|port| !doors.contains(port)) {
        bail!("nobody listens on port {port} of the machine");
    }
    let all = connections(at.address)?;
    let flows: Vec<Flow> = all.iter().map(|one| one.flow).collect();
    let clients = all.iter().filter(|one| at.leads(&one.flow));
    let holders: BTreeMap<Flow, _> = clients.map(|one| (one.flow, &one.holders)).collect();
    let clients: BTreeSet<Flow> = holders.keys().copied().collect();
    let (leave, homes) = who.choose(&clients);
    fs::write(place.join(BOOT), boot())?;
    write(place, LEAVE, &leave)?;
    let text: Vec<String> = homes.iter().map(Ipv4Addr::to_string).collect();
    fs::write(place.join(HOMES), text.join("\n"))?;
    let mut servers: BTreeSet<u32> = leave
        .iter()
        .flat_map(|flow| holders[flow])
        .copied()
        .collect();
    if servers.is_empty() {
        // Nobody is there, and whoever comes gets to these.
        servers = sockets::listeners(FIRST, &at.port);
    }
    let others = sockets::processes().filter(|one| !servers.contains(one));
    let others = others.filter(|one| *one != std::process::id());
    let ours = ours(place);
    let others: Vec<Server> = others
        .map(|one| Server::of(one, &[], &doors, &ours))
        .collect();
    let servers = servers.into_iter();
    let mut servers: Vec<Server> = servers
        .map(|one| Server::of(one, &all, &doors, &ours))
        .collect();
    // That somebody only adds to a file is no reason to refuse.
    let adds = servers.iter().chain(&others).flat_map(|one| &one.adds);
    let adds: Vec<String> = adds.cloned().collect();
    writes_at_times(place, &mut servers, &adds)?;
    fs::write(place.join(MARK), "")?;
    let others = others.iter().filter(|one| {
        let is_of_the_system = |file: &String| OF_THE_SYSTEM.iter().any(|of| file.starts_with(of));
        !one.writes.iter().all(is_of_the_system)
    });
    let mut beside = doors.clone();
    beside.retain(|port| !at.port.contains(port));
    let by_these = |flow: &Flow| beside.contains(&flow.machine.port());
    Ok(Chosen {
        all: clients.len(),
        anywhere: at.port.iter().all(|port| sockets::is_open(FIRST, *port)),
        elsewhere: flows.into_iter().filter(by_these).collect(),
        beside: beside.iter().copied().collect(),
        others: others.map(|one| one.name.clone()).collect(),
        servers,
        leave,
        homes,
        hops: Hops::of(FIRST),
    })
}

/// A server may open a file only for as long as it writes it, and then nobody sees it do so. But
/// its kernel counts how much it writes. If that has become more at the second look, whatever
/// has been written since the first one is named as if it was open. By the third one nobody may
/// ask the server anything any more, and there is no time for that.
fn writes_at_times(place: &Path, servers: &mut [Server], adds: &[String]) -> Result<()> {
    let (looked, found) = (place.join(LOOKED), place.join(FOUND));
    let Ok(before) = fs::read_to_string(&looked) else {
        let now = servers
            .iter()
            .filter_map(|one| Some((one.process, has_written(one.process)?)));
        let all: Vec<String> = now.map(|(who, much)| format!("{who} {much}")).collect();
        fs::write(looked, all.join("\n"))?;
        return Ok(());
    };
    if !found.exists() {
        let of = |line: &str| {
            let (who, much) = line.split_once(' ')?;
            Some((who.parse::<u32>().ok()?, much.parse::<u64>().ok()?))
        };
        let before: BTreeMap<u32, u64> = before.lines().filter_map(of).collect();
        // One that was not there has begun since then, and with nothing.
        let more = servers
            .iter()
            .find(|one| has_written(one.process) > before.get(&one.process).copied().or(Some(0)));
        // It may have more files than can be looked at now. In the copy there is time for that.
        let all = more.and_then(|_| at_ease(|| Written::since(&looked, adds, TO_LOOK)).ok());
        let who = more.map_or(0, |one| one.process).to_string();
        let all = all.unwrap_or_default().some;
        fs::write(&found, [&[who], &all[..]].concat().join("\n"))?;
    }
    let all = fs::read_to_string(found)?;
    let (who, all) = all.split_once('\n').unwrap_or((&all, ""));
    let at = servers
        .iter()
        .position(|one| one.process.to_string() == who);
    if let Some(server) = servers.get_mut(at.unwrap_or(0)) {
        server.writes.extend(all.lines().map(str::to_owned));
        server.writes.sort_unstable();
        server.writes.dedup();
    }
    Ok(())
}

/// What takes longer is not to keep the server from its work.
fn at_ease<T>(does: impl FnOnce() -> T) -> T {
    // SAFETY: setpriority has no conditions.
    let goes = |how| unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, how) };
    goes(10);
    let done = does();
    goes(FIRST_OF_ALL);
    done
}

/// How many bytes a process has written to disks, and those whom it has begun and who have ended.
fn has_written(process: u32) -> Option<u64> {
    let all = fs::read_to_string(format!("/proc/{process}/io")).ok()?;
    let line = all
        .lines()
        .find_map(|line| line.strip_prefix("write_bytes:"));
    line?.trim().parse().ok()
}

fn wrote(place: &Path) -> Result<Written> {
    let all = Written::since(&place.join(MARK), &[], TO_LOOK_LONG)?;
    if all.many > 0 {
        // SAFETY: sync has no conditions. The machine may be switched off after that.
        unsafe { libc::sync() };
    }
    Ok(all)
}

/// A connection of the servers, and who was the last to say something on it.
#[derive(Serialize, Deserialize)]
pub struct Talk {
    pub flow: Flow,
    /// Somebody is here who asks the servers. Or else they ask somebody.
    pub is_client: bool,
    pub last: Last,
}

fn talks(at: &At) -> Result<Vec<Talk>> {
    // In this order: who is accepted between the two is among the second.
    let unheard = sockets::not_heard(FIRST).into_iter();
    let mut talks: Vec<Talk> = unheard
        .filter(|flow| at.leads(flow))
        .map(|flow| Talk {
            flow,
            is_client: true,
            last: Last::Unread,
        })
        .collect();
    let all = connections(at.address)?;
    let clients = all.iter().filter(|one| at.leads(&one.flow));
    let servers: BTreeSet<u32> = clients.flat_map(|one| &one.holders).copied().collect();
    for one in all.iter().filter(|one| !one.holders.is_disjoint(&servers)) {
        match one.last() {
            Ok(last) => talks.push(Talk {
                flow: one.flow,
                is_client: at.leads(&one.flow),
                last,
            }),
            // Its holder has let go of it, or has ended.
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || matches!(error.raw_os_error(), Some(libc::EBADF | libc::ESRCH)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(talks)
}

fn again(place: &Path, at: &At, all: bool) -> Result<Vec<Flow>> {
    let homes = fs::read_to_string(place.join(HOMES)).context("nobody has been chosen")?;
    let homes: HashSet<Ipv4Addr> = homes.split_whitespace().flat_map(str::parse).collect();
    let is_theirs = |flow: &Flow| at.leads(flow) && (all || homes.contains(flow.peer.ip()));
    let mut leave = read(place, LEAVE)?;
    // Whoever has only begun leaves as well, and so does he whom the server has not
    // accepted yet: he waits in the copy as he does here. In this order: who gets
    // further between two of them is among the next.
    let known = sockets::known(FIRST).filter(|(flow, _)| *flow.machine.ip() == at.address);
    let (doors, others): (Vec<_>, Vec<_>) = known.partition(|(flow, _)| at.leads(flow));
    let begun = doors.into_iter().filter(|(_, begins)| *begins);
    let begun = begun.map(|(flow, _)| flow);
    let waiting = sockets::not_taken(FIRST).into_iter();
    let clients = at.clients()?.into_iter().map(|one| one.flow);
    leave.extend(begun.chain(waiting).chain(clients).filter(is_theirs));
    if all {
        // So does what the machine has with another one of the cluster, whoever has
        // begun that, and however far it is.
        let ours = ours(place);
        let given = others.into_iter().map(|(flow, _)| flow);
        let given: HashSet<Flow> = given.filter(|flow| ours.contains(flow.peer.ip())).collect();
        write(place, GIVEN, &given)?;
        // Before the machine is copied: in the copy the server may begin something as soon as
        // that has its own address.
        if !place.join(RESERVED).exists() {
            fs::write(place.join(RESERVED), fs::read(RESERVED_PORTS)?)?;
        }
        reserve(&given)?;
        leave.extend(given);
    }
    write(place, LEAVE, &leave)?;
    fs::write(place.join(MARK), "")?;
    Ok(leave.into_iter().collect())
}

fn leave(place: &Path, at: &At) -> Result<BTreeSet<Ipv4Addr>> {
    if has_forgotten(place) {
        return Ok(BTreeSet::new());
    }
    may_speak(place, at.address)?;
    let is_first = place.join(LEAVE).exists();
    let leave = read(place, if is_first { LEAVE } else { LEFT })?;
    if is_first {
        // In this order: who is accepted between the two is among the second.
        let mut waiting = sockets::not_taken(FIRST);
        waiting.retain(|one| leave.contains(one));
        write(place, REST, &waiting)?;
        // What it has with others in the cluster it may keep until it starts again:
        // nobody hears what it says there. It might end by itself without them.
        let given = read(place, GIVEN).unwrap_or_default();
        let find = || Ok(sockets::open(|_, _| true));
        let mut all = find()?;
        all.retain(|one| leave.contains(&one.flow) && !given.contains(&one.flow));
        end_all(all, find)?;
        fs::rename(place.join(LEAVE), place.join(LEFT))?;
    }
    let there = sockets::not_taken(FIRST).into_iter();
    let there = there.chain(at.clients()?.into_iter().map(|one| one.flow));
    let there = there.filter(|flow| at.leads(flow) && !leave.contains(flow));
    Ok(there.map(|flow| *flow.peer.ip()).collect())
}

/// Gives how many clients have come, how many connections beside them, and which of these
/// nobody knows but the copy.
fn take(
    place: &Path,
    address: Ipv4Addr,
    own: Ipv4Addr,
    until: Instant,
) -> Result<(usize, usize, Vec<Flow>)> {
    let mut here = Netlink::open()?;
    let index = loopback(&mut here)?;
    let kept = loop {
        let all = here.addresses()?;
        let has = |address| all.iter().any(|one| one.own == Some(address));
        // Until it has a way of its own whoever begins something does so by the last one, and
        // by an address that is kept.
        if has(own) && has(address) && here.has_way_beside(index)? {
            let kept = all.iter().filter(|one| one.link == index);
            let kept = kept
                .filter_map(|one| one.own)
                .filter(|own| !own.is_loopback());
            break kept.collect::<HashSet<_>>();
        }
        ensure!(
            Instant::now() < until,
            "the copy does not get its address, or loses the machine's"
        );
        thread::sleep(TICK);
    };
    let leave = read(place, LEAVE)?;
    // In this order: who is accepted between the two is among the second.
    let waiting = sockets::not_taken(FIRST).into_iter();
    let waiting = waiting.filter(|one| *one.machine.ip() == address);
    let (waiting, rest): (Vec<_>, Vec<_>) = waiting.partition(|one| leave.contains(one));
    let (came, others): (Vec<_>, Vec<_>) = connections(address)?
        .into_iter()
        .partition(|one| leave.contains(&one.flow));
    write(place, REST, &rest)?;
    end_all(others, || connections(address))?;
    let came = came.into_iter().map(|one| one.flow).chain(waiting);
    let mut given = read(place, GIVEN).unwrap_or_default();
    let (beside, came): (HashSet<Flow>, HashSet<Flow>) =
        came.partition(|flow| given.contains(flow));
    // A server may have begun something after the machine was asked what it has, and before
    // it was copied, or here before the copy had its own address. Nobody has heard that, and
    // the kernel says it again by the machine's address. Another machine of the cluster may
    // hear it from here once it is known. Nobody else would, for minutes: that is over.
    let ours = ours(place);
    let mut late = unanswered(&kept)?;
    late.retain(|one| !leave.contains(&one.flow));
    let may_go_on = |flow: &Flow| *flow.machine.ip() == address && ours.contains(flow.peer.ip());
    let (late, lost): (Vec<_>, Vec<_>) = late.into_iter().partition(|one| may_go_on(&one.flow));
    end_all(lost, || unanswered(&kept))?;
    let late: Vec<Flow> = late.into_iter().map(|one| one.flow).collect();
    if !late.is_empty() {
        given.extend(&late);
        write(place, GIVEN, &given)?;
    }
    reserve(&given)?;
    // By the port of one that nobody knew of it may have begun another one already. Nobody
    // has heard that, and nobody could tell the two apart.
    let ends: HashSet<(SocketAddrV4, u16)> = given
        .iter()
        .map(|one| (one.peer, one.machine.port()))
        .collect();
    let own_address = HashSet::from([own]);
    let doubles = || {
        let mut all = unanswered(&own_address)?;
        all.retain(|one| ends.contains(&(one.flow.peer, one.flow.machine.port())));
        Ok(all)
    };
    end_all(doubles()?, doubles)?;
    Ok((came.len(), beside.len() + late.len(), late))
}

/// Nobody in the copy gets the port of one of these for a connection of his own. If both
/// had the same at one other machine they would be one there, once that speaks to the
/// copy by its own address. If that cannot be had there is no copy.
fn reserve(given: &HashSet<Flow>) -> Result<()> {
    let before = fs::read_to_string(RESERVED_PORTS).context("which ports are kept free")?;
    let before = before.trim().to_owned();
    let mut all: BTreeSet<String> = given
        .iter()
        .map(|one| one.machine.port().to_string())
        .collect();
    all.extend((!before.is_empty()).then_some(before));
    let all: Vec<String> = all.into_iter().collect();
    fs::write(RESERVED_PORTS, all.join(",")).context("keeping the ports of these free")
}

/// Ends what a program had not accepted yet, once it does: in the copy those who
/// have not come with it, and in the original those who have left.
fn rest(place: &Path) -> Result<()> {
    if !place.join(REST).exists() || has_forgotten(place) {
        return Ok(()); // it is done
    }
    let until = Instant::now() + TO_ACCEPT;
    let mut rest = read(place, REST)?;
    while !rest.is_empty() && Instant::now() < until {
        let begun = Instant::now();
        // In this order: who is accepted between the two is among the second.
        let waiting: HashSet<Flow> = sockets::not_taken(FIRST).into_iter().collect();
        if !rest.is_subset(&waiting) {
            let mut taken = sockets::open(|_, _| true);
            taken.retain(|one| rest.contains(&one.flow));
            let again = end(&taken);
            rest.retain(|one| waiting.contains(one));
            for one in &taken {
                rest.remove(&one.flow);
            }
            rest.extend(again);
        }
        // The server is busy, or it would have accepted them. The processor is
        // for it: this takes a tenth of one at most.
        thread::sleep((begun.elapsed() * 9).max(TICK * 10));
    }
    fs::remove_file(place.join(REST))?;
    Ok(())
}

/// Everybody whom the kernel knows by these doors, unless the machine's address
/// is not there any more: then it has started again, and knows nobody. Of those
/// who have left it may know somebody for minutes yet, if its server ended the
/// connection while nobody could hear that.
fn still(
    at: &At,
    own: Option<Ipv4Addr>,
    direct: Option<&Path>,
    given: Option<&Path>,
    but: Option<&Path>,
) -> Result<Option<Vec<(Flow, bool)>>> {
    let addresses = Netlink::open()?.addresses()?;
    if !addresses.iter().any(|one| one.own == Some(at.address)) {
        return Ok(None);
    }
    let doors: Vec<At> = at.and(own).collect();
    let given = given.map(|place| read(place, GIVEN).unwrap_or_default());
    let given = given.unwrap_or_default();
    let is_meant = |flow: &Flow| doors.iter().any(|at| at.leads(flow)) || given.contains(flow);
    let all = sockets::known(FIRST).filter(|(flow, _)| is_meant(flow));
    let mut all: Vec<(Flow, bool)> = all.collect();
    if let Some(place) = but.filter(|place| !has_forgotten(place)) {
        let left = read(place, LEFT)?;
        all.retain(|(flow, _)| !left.contains(flow));
    }
    if let Some(place) = direct {
        // The others by that address are the original's, and are only waited for
        // here. Or they are the copy's, but not from outside: they came by the
        // original's worker, which has forgotten them, and get here no more.
        let ways = far::Ways::of(place).ok();
        let may_come = |flow: &Flow| ways.as_ref().is_some_and(|ways| ways.may_come(flow));
        all.retain(|(flow, _)| *flow.machine.ip() != at.address || may_come(flow));
    }
    Ok(Some(all))
}

fn may_be_direct(place: &Path) -> Result<()> {
    let mut ways = far::Ways::of(place)?;
    let all = read(place, DIRECT)?;
    all.iter().try_for_each(|flow| ways.may_be_direct(flow))
}

fn are_direct(place: &Path, once: bool) -> Result<Vec<Flow>> {
    let ways = far::Ways::of(place)?;
    let mut left = read(place, DIRECT)?;
    let until = Instant::now() + TO_COME;
    loop {
        // Whoever has only begun may never be heard of again.
        let known = sockets::known(FIRST).filter(|(_, begins)| !begins);
        let known: HashSet<Flow> = known.map(|(flow, _)| flow).collect();
        left.retain(|flow| known.contains(flow) && !ways.is_direct(flow));
        if left.is_empty() || Instant::now() > until {
            break;
        }
        let mut silent = sockets::open(|_, _| true);
        silent.retain(|one| left.contains(&one.flow));
        sockets::ask(&silent);
        if once {
            break;
        }
        thread::sleep(TO_ANSWER);
    }
    Ok(left.into_iter().collect())
}

fn part(place: &Path, own: Option<Ipv4Addr>, at_once: bool) -> Result<()> {
    let given = read(place, GIVEN).unwrap_or_default();
    let is_its = |flow: &Flow| given.contains(flow) || Some(*flow.machine.ip()) == own;
    if let Some(own) = own {
        // Or what is ended here is begun again at once. Without that the most of it is told all the same.
        let _ = far::begin_no_more(own);
    }
    let mut all = sockets::open(|_, _| true);
    all.retain(|one| is_its(&one.flow));
    // What the original has begun since nobody hears it may be the copy's by now, and it would
    // wait for an answer. To the copy one may still come, after which nobody would end it.
    let ours = ours(place);
    let mut begun = sockets::unanswered(|_, remote| !at_once || ours.contains(&remote));
    begun.retain(|one| at_once || is_its(&one.flow));
    all.extend(begun);
    for one in all {
        let _ = one.end(); // or its holder has let go of it
    }
    let until = Instant::now() + TO_PART;
    while !at_once && Instant::now() < until && sockets::unheard(FIRST).iter().any(is_its) {
        thread::sleep(TICK * 10);
    }
    Ok(())
}

/// A copy on another worker may say nothing by its own address before it is decided that it has
/// these clients, or its server would do what the original's does as well. Once it is decided it
/// has to, or what its server begins gets nowhere. So somebody stays here who sees that by
/// himself: all those who have brought this about may be killed just then. He goes with the copy.
fn leave_a_listener(place: &Path, address: Ipv4Addr, own: Ipv4Addr) -> Result<()> {
    let mut listener = Command::new(env::current_exe()?);
    listener.args(["clients", "speak", "--own", &own.to_string()]);
    listener.args(["--address", &address.to_string(), "--once-heard"]);
    listener.arg(place);
    let nothing = || Stdio::null();
    listener
        .stdin(nothing())
        .stdout(nothing())
        .stderr(nothing());
    // SAFETY: setsid is async-signal-safe. Whoever runs this may end what belongs to him.
    unsafe {
        listener.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    listener
        .spawn()
        .context("leaving somebody in the copy who listens")?;
    Ok(())
}

/// Waits until somebody has come: the valve sends nobody here before it is decided that he is
/// the copy's. Whoever says nothing is asked something, which gets no further than to the
/// valve before that. If this is never decided the copy is removed, and has said nothing.
fn is_heard(place: &Path, address: Ipv4Addr) -> Result<bool> {
    let heard = far::Heard::at(place)?;
    let since = Instant::now();
    let (mut asked, mut times) = (since, 0);
    while !heard.is_there()? {
        if since.elapsed() > TO_BE_DECIDED {
            return Ok(false);
        }
        if asked.elapsed() > NOW_AND_THEN {
            // Each time others, as some may have left.
            let mut all = connections(address)?;
            let from = times * A_FEW % all.len().max(1);
            all.rotate_left(from);
            all.truncate(A_FEW);
            sockets::ask(&all);
            (asked, times) = (Instant::now(), times + 1);
        }
        thread::sleep(TICK * 5);
    }
    Ok(true)
}

fn loopback(here: &mut Netlink) -> Result<u32> {
    let links = here.links()?;
    let loopback = links.iter().find(|link| link.name == "lo");
    Ok(loopback.context("the machine has no loopback")?.index)
}

fn keep(address: Ipv4Addr, place: &Path) -> Result<()> {
    let all = place.parent().context("no place")?;
    let turn = File::open(all)?;
    turn.lock()?;
    fs::write(place.join("keeps"), "")?;
    let before = all.join("arp_announce");
    if !before.exists() {
        fs::write(before, fs::read(ARP_ANNOUNCE)?)?;
    }
    let mut here = Netlink::open()?;
    let index = loopback(&mut here)?;
    here.add_address(index, address, 32)?;
    // A copy's card gets its new address with nobody on it for a moment, and whoever begins a
    // connection just then would hear that there is no way. By this one nobody hears him, and
    // he says it again.
    here.add_last_way(index)?;
    // Nobody but the card's own address asks the others who they are.
    fs::write(ARP_ANNOUNCE, "2")?;
    far::hush(address).context("seeing to it that a copy is born silent")
}

/// Whoever copies this machine now for something else wants a copy that speaks. But not while
/// another one of these is about to copy it.
fn may_speak(place: &Path, address: Ipv4Addr) -> Result<()> {
    let all = place.parent().context("no place")?;
    let turn = File::open(all)?;
    turn.lock()?;
    let mut others = fs::read_dir(all)?.flatten().map(|one| one.path());
    if others.any(|other| other != place && other.join(LEAVE).exists()) {
        return Ok(());
    }
    far::speak(address)
}

fn release(address: Ipv4Addr, place: &Path) -> Result<()> {
    may_speak(place, address)?;
    let all = place.parent().context("no place")?;
    let turn = File::open(all)?;
    turn.lock()?;
    match fs::remove_file(place.join("keeps")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        done => done?,
    }
    // If the machine has started again since then these are not kept free any more, and others
    // may be, for a copy that is made of it just now.
    if let Ok(before) = fs::read(place.join(RESERVED))
        && !has_forgotten(place)
    {
        fs::write(RESERVED_PORTS, before)?;
    }
    let mut others = fs::read_dir(all)?.flatten();
    if !others.any(|other| other.path().join("keeps").exists()) {
        let mut here = Netlink::open()?;
        let index = loopback(&mut here)?;
        here.remove_last_way(index)?;
        here.remove_addresses(|one| one.link == index && one.own == Some(address))?;
        let before = all.join("arp_announce");
        fs::write(ARP_ANNOUNCE, fs::read(&before)?)?;
        fs::remove_file(before)?;
    }
    Ok(())
}

pub fn run(errand: &Errand) -> Result<String> {
    match errand {
        Errand::Keep { address, place } => keep(*address, place).map(|()| String::new()),
        Errand::Release { address, place } => release(*address, place).map(|()| String::new()),
        Errand::Choose { place, doors, who } => {
            Ok(serde_json::to_string(&choose(place, doors, who)?)?)
        }
        Errand::Talks { doors } => Ok(serde_json::to_string(&talks(doors)?)?),
        Errand::Again { place, doors, all } => {
            Ok(serde_json::to_string(&again(place, doors, *all)?)?)
        }
        Errand::Take {
            place,
            address,
            own,
            patience,
            hushed,
        } => {
            let until = Instant::now() + Duration::from_secs(*patience);
            let came = take(place, *address, *own, until)?;
            if !hushed {
                far::speak_first(*own)?; // the fence is there
            }
            Ok(serde_json::to_string(&came)?)
        }
        Errand::Speak {
            own,
            once_heard,
            address,
        } => {
            if let (Some(place), Some(address)) = (once_heard, address)
                && !is_heard(place, *address)?
            {
                return Ok(String::new());
            }
            // Whoever has decided it says so as well.
            let turn = File::open(env::current_exe()?)?;
            turn.lock()?;
            far::speak(*own).map(|()| String::new())
        }
        Errand::CanGoFar => far::can().map(|()| String::new()),
        Errand::GoFar {
            place,
            address,
            own,
            hushed,
        } => {
            let direct = far::open(place, *address, *own)?;
            if *hushed {
                leave_a_listener(place, *address, *own)?;
            }
            if !direct.is_empty() {
                write(place, DIRECT, &direct)?;
            }
            Ok(String::new())
        }
        Errand::MayBeDirect { place } => may_be_direct(place).map(|()| String::new()),
        Errand::AreDirect { place, once } => Ok(serde_json::to_string(&are_direct(place, *once)?)?),
        Errand::Rest { place } => rest(place).map(|()| String::new()),
        Errand::Leave { place, doors } => Ok(serde_json::to_string(&leave(place, doors)?)?),
        Errand::Still {
            doors,
            own,
            direct,
            given,
            but,
            beside,
        } => Ok(serde_json::to_string(&still(
            &doors.and_by(beside),
            *own,
            direct.as_deref(),
            given.as_deref(),
            but.as_deref(),
        )?)?),
        Errand::Part {
            place,
            own,
            at_once,
        } => part(place, *own, *at_once).map(|()| String::new()),
        Errand::Wrote { place } => Ok(serde_json::to_string(&wrote(place)?)?),
        Errand::Close { doors, own } => {
            for at in doors.and(*own) {
                for one in at.clients()? {
                    let _ = one.end(); // it is told again, until nobody is left
                }
            }
            Ok(String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_taken_evenly() {
        let of = |text: &str, all| {
            let part: Part = text.parse().unwrap();
            (0..all).filter(|at| part.takes(*at)).count()
        };
        assert_eq!(of("1/2", 10), 5);
        assert_eq!(of("1/2", 1), 0, "who is alone stays");
        assert_eq!(of("1/3", 9), 3);
        assert_eq!(of("2/3", 9), 6);
        assert_eq!(of("1/1", 7), 7);
        let part: Part = "1/3".parse().unwrap();
        assert!(!part.takes(0) && !part.takes(1) && part.takes(2));
        for wrong in ["0/2", "3/2", "1", "a/b"] {
            assert!(wrong.parse::<Part>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn who_leads_to_whom() {
        let ways = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
lo\t00000000\t00000000\t0001\t0\t0\t9\t00000000\t0\t0\t0
eth0\t00000000\t0100400A\t0003\t0\t0\t0\t00000000\t0\t0\t0
eth0\t0000400A\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
eth0\t0700400A\t0900400A\t0003\t0\t0\t0\tFFFFFFFF\t0\t0\t0
";
        let near = "\
IP address       HW type     Flags       HW address            Mask     Device
10.64.0.1        0x1         0x2         02:00:0a:40:00:01     *        eth0
10.64.0.5        0x1         0x6         02:00:0a:40:00:05     *        eth0
10.64.0.6        0x1         0x0         00:00:00:00:00:00     *        eth0
10.64.0.9        0x1         0x2         02:00:0a:40:00:09     *        eth0
";
        let hops = Hops::read(ways, near);
        let to = |d| hops.to(Ipv4Addr::new(10, 64, 0, d)).map(|hop| hop[5]);
        assert_eq!(
            hops.to(Ipv4Addr::new(9, 9, 9, 9)),
            Some([2, 0, 10, 64, 0, 1])
        );
        assert_eq!(to(5), Some(5), "who is here is reached by himself");
        assert_eq!(to(6), None, "he has not answered");
        assert_eq!(to(7), Some(9), "the nearest way goes first");
        assert_eq!(Hops::read("", "").to(Ipv4Addr::LOCALHOST), None);
    }

    #[test]
    fn a_file_is_written_by_way_of_the_memory() {
        let maps = "\
7f0000000000-7f0000001000 rw-s 00000000 fe:00 131      /srv/a store.db
7f0000001000-7f0000002000 r--s 00000000 fe:00 132      /usr/lib/locale/C.utf8
7f0000002000-7f0000003000 rw-p 00001000 fe:00 133      /usr/lib/libc.so.6
7f0000003000-7f0000004000 rw-s 00000000 00:01 1024     /dev/zero (deleted)
7f0000004000-7f0000005000 rw-s 00000000 00:01 1025     /memfd:pool (deleted)
7f0000005000-7f0000006000 rw-s 00000000 00:1a 2        /dev/shm/PostgreSQL.1234
7f0000006000-7f0000007000 rw-s 00000000 fe:00 134      /tmp/hsperfdata_root/1
7f0000007000-7f0000008000 rw-p 00000000 00:00 0
7ffc00000000-7ffc00001000 rw-p 00000000 00:00 0        [stack]
";
        assert_eq!(mapped(maps).collect::<Vec<_>>(), ["/srv/a store.db"]);
    }

    #[test]
    fn a_client_is_meant_by_address_or_by_connection() {
        let flow = |peer: &str| Flow {
            machine: "10.9.0.2:22".parse().unwrap(),
            peer: peer.parse().unwrap(),
        };
        let all = ["10.9.0.1:5", "10.9.0.1:6", "10.9.0.3:5"].map(flow);
        let all: BTreeSet<Flow> = all.into_iter().collect();
        let of = |peers: &[&str]| {
            let peer = peers.iter().map(|one| one.parse().unwrap()).collect();
            let who = Who {
                take: "1/2".parse().unwrap(),
                peer,
                together: false,
            };
            who.choose(&all).0.len()
        };
        assert_eq!(of(&["10.9.0.1"]), 2);
        assert_eq!(of(&["10.9.0.1:6"]), 1);
        assert_eq!(of(&["10.9.0.1:6", "10.9.0.3"]), 2);
        assert_eq!(of(&["10.9.0.9"]), 0);
        assert_eq!(of(&[]), 1);
        let who = Who {
            take: "1/2".parse().unwrap(),
            peer: vec![],
            together: true,
        };
        let (leave, homes) = who.choose(&all);
        assert_eq!(homes, [Ipv4Addr::new(10, 9, 0, 3)]);
        assert_eq!(leave, [flow("10.9.0.3:5")]);
    }
}
