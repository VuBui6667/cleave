//! What runs inside the machine, and after the copy in both halves of it.
//!
//! In the original it pulls the cables of the containers that leave, stops
//! everything for the instant of the copy, and lets the rest go on. In the
//! copy it wakes those that left, at the far end of a tunnel that takes the
//! place of their cables. Neither half needs anybody to tell it so:
//!
//! ```text
//!     copy                              original
//!      | hello ------------------------->|  the network carries both ways
//!      |<------------------------- hello |
//!      | arrived ----------------------->|  decides, once: moved
//!      |                                 |  opens its end of the tunnel
//!      |<------------------------- yours |
//!      | wakes them                      |
//! ```
//!
//! The decision is a symbolic link in the original, which can be made only
//! once: `moved-ADDRESS`, or `home` if the copy has not come in time, says no,
//! or somebody outside has given up. The copy wakes nobody before it hears
//! `yours`; every message is repeated until it is answered.
//!
//! The copy begins as the original in every bit, waiting for itself to come.
//! It may not take itself for the original, however late it wakes, and go on
//! by itself: that is only for who can prove to be the original.

use std::fmt::{self, Display};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::netlink::{self, Link, Neighbour, Netlink};

const TICK: Duration = Duration::from_millis(10);
/// The bridge's own address in the copy: its old one is the original's.
const ELSEWHERE: netlink::Mac = [0x02, 0xc1, 0xea, 0x7e, 0, 1];

/// What both halves know, from outside.
#[derive(Serialize, Deserialize, Clone)]
pub struct Facts {
    /// No other cut's halves answer to it.
    pub word: String,
    /// The original's own address, and the card that has it.
    pub address: Ipv4Addr,
    pub card: String,
    pub tunnel: u32,
    /// Seconds from standing still until the original goes on by itself.
    pub patience: u64,
    pub leave: Vec<Container>,
    pub stay: Vec<Container>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Container {
    pub id: String,
    pub process: u32,
    /// Its restart policy.
    pub policy: String,
}

/// Where in the machine everything is; found once, before anything is touched.
#[derive(Serialize, Deserialize)]
struct Places {
    boot: String,
    port: u16,
    bridge: String,
    cables: Vec<String>,
    leaving: Vec<PathBuf>,
    staying: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Home,
    Moved(Ipv4Addr),
}

impl Display for Decision {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Home => write!(to, "home"),
            Self::Moved(address) => write!(to, "moved-{address}"),
        }
    }
}

impl FromStr for Decision {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        match text.strip_prefix("moved-") {
            Some(address) => Ok(Self::Moved(address.parse()?)),
            None if text == "home" => Ok(Self::Home),
            None => bail!("no decision: {text}"),
        }
    }
}

/// The processes of a container, to be stopped together.
struct Group {
    freeze: File,
    events: File,
}

impl Group {
    fn open(path: &Path) -> Result<Self> {
        let open = |name: &str, write| {
            let path = path.join(name);
            OpenOptions::new()
                .read(!write)
                .write(write)
                .open(&path)
                .with_context(|| format!("{}", path.display()))
        };
        Ok(Self {
            freeze: open("cgroup.freeze", true)?,
            events: open("cgroup.events", false)?,
        })
    }

    fn freeze(&mut self, still: bool) -> Result<()> {
        Ok(self.freeze.write_all(if still { b"1" } else { b"0" })?)
    }

    fn is_still(&mut self) -> Result<bool> {
        let mut events = String::new();
        self.events.rewind()?;
        self.events.read_to_string(&mut events)?;
        Ok(events.lines().any(|line| line == "frozen 1"))
    }
}

/// The hardware addresses that a network knew. While they are forgotten the
/// kernel keeps what is sent to them, so that nothing needs to be sent again
/// when somebody answers for them.
struct Known {
    network: Netlink,
    /// Only these, or everybody.
    only: Option<Vec<Ipv4Addr>>,
    forgotten: Vec<Neighbour>,
}

impl Known {
    fn forget(&mut self) -> Result<()> {
        for one in self.network.neighbours()? {
            if self
                .only
                .as_ref()
                .is_none_or(|only| only.contains(&one.address))
            {
                self.network.forget(&one)?;
                self.forgotten.push(one);
            }
        }
        Ok(())
    }

    fn remember(&mut self) {
        for one in self.forgotten.drain(..) {
            // Should it fail, the kernel asks for the address by itself.
            let _ = self.network.answer_for(&one);
        }
    }
}

enum Phase {
    /// Everything runs.
    Whole,
    /// The original, until it is decided; and the copy, until it has its
    /// address.
    Still {
        since: Instant,
        /// How often the machine had been carried on.
        carried: Option<u64>,
        /// Whether somebody outside has said that this is the original.
        original: bool,
    },
    /// The original, afterwards.
    Decided(Decision),
    /// The copy, and what it says until it is answered.
    Asks(String),
    /// The copy, with its containers.
    Awake,
    /// The copy, when they have gone on in the original.
    Sleeps,
}

/// How often this machine was carried on from a saved state. Virtax writes it
/// into the memory of a copy before the first instruction runs there, so that
/// nobody in the copy can look too early.
fn carried() -> Option<u64> {
    let memory = std::env::var_os("CLEAVE_MEMORY").unwrap_or_else(|| "/dev/mem".into());
    let mut page = [0; 24]; // a name, a version, why, and how often
    let page_at = 0xd0000;
    File::open(memory)
        .and_then(|memory| memory.read_exact_at(&mut page, page_at))
        .ok()?;
    let often = <[u8; 8]>::try_from(&page[16..]).ok()?;
    page.starts_with(b"virtaxcb")
        .then(|| u64::from_ne_bytes(often))
}

pub struct Half {
    place: PathBuf,
    facts: Facts,
    places: Places,
    phase: Phase,
    /// How long those that left stood still.
    away: Duration,
    /// Why the copy did not want them.
    why: String,
    here: Netlink,
    leaving: Vec<Group>,
    staying: Vec<Group>,
    known_to_leaving: Vec<Known>,
    known_to_staying: Vec<Known>,
    copy: UdpSocket,
    waiting: Vec<UnixStream>,
    /// The kernel asks for hardware addresses for longer than it would.
    patient: bool,
}

fn boot() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")?)
}

fn docker(words: &[&str], containers: &[Container]) -> Result<()> {
    if containers.is_empty() {
        return Ok(());
    }
    let output = Command::new("docker")
        .args(words)
        .args(containers.iter().map(|one| &one.id))
        .output()?;
    ensure!(
        output.status.success(),
        "docker {}: {}",
        words.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Should the machine start again while those that leave are away, Docker must
/// not start them beside the others: until it is over they have no policy.
fn policies(leave: &[Container], own: bool) -> Result<()> {
    for one in leave.iter().filter(|one| one.policy != "no") {
        let policy = if own { &one.policy } else { "no" };
        docker(
            &["update", &format!("--restart={policy}")],
            std::slice::from_ref(one),
        )?;
    }
    Ok(())
}

/// The cgroup of a container: as far down its first process's path as the
/// container's name goes.
fn group(one: &Container) -> Result<PathBuf> {
    let mounts = fs::read_to_string("/proc/mounts")?;
    let all = mounts.lines().find_map(|line| {
        let words: Vec<_> = line.split(' ').collect();
        (words.get(2) == Some(&"cgroup2")).then(|| words[1])
    });
    let root = Path::new(all.context("the machine has no cgroups of the second kind")?);
    let all = fs::read_to_string(format!("/proc/{}/cgroup", one.process))?;
    let path = all
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .context("no cgroup")?;
    let named = Path::new(path)
        .ancestors()
        .filter(|at| {
            at.file_name()
                .is_some_and(|name| name.to_string_lossy().contains(&one.id))
        })
        .last()
        .with_context(|| format!("container {} is in the cgroup {path}", one.id))?;
    Ok(root.join(named.strip_prefix("/")?))
}

/// Finds everything, and starts the half that stays when this ends.
pub fn prepare(place: &Path) -> Result<()> {
    let facts: Facts = serde_json::from_slice(&fs::read(place.join("facts"))?)?;
    let mut here = Netlink::open()?;
    let links = here.links()?;
    let named = |name: &str| links.iter().find(|link| link.name == name);
    let card = named(&facts.card).with_context(|| format!("no {}", facts.card))?;
    ensure!(
        here.address(card.index)? == Some(facts.address),
        "the machine's {} does not have {}",
        facts.card,
        facts.address
    );
    let mut cables: Vec<&Link> = vec![];
    for one in &facts.leave {
        let peers = netlink::inside(one.process, || Netlink::open()?.links())?;
        for peer in peers.iter().filter_map(|link| link.peer) {
            let cable = links.iter().find(|link| link.index == peer);
            let cable = cable.context("a container's network has no end in the machine")?;
            if !cables.iter().any(|known| known.index == cable.index) {
                cables.push(cable);
            }
        }
    }
    let mut bridges: Vec<_> = cables.iter().map(|cable| cable.master).collect();
    bridges.dedup();
    let [Some(bridge)] = bridges[..] else {
        bail!("what leaves is not on one bridge");
    };
    let bridge = links.iter().find(|link| link.index == bridge);
    let bridge = bridge.context("no bridge")?;
    // Whether the kernel makes such a tunnel is asked now, and not later.
    let trial = format!("cleave-{:x}", facts.tunnel);
    here.add_tunnel(&trial, facts.tunnel, facts.address, bridge)
        .context("the machine's kernel makes no VXLAN tunnel")?;
    if let Some(trial) = here.links()?.iter().find(|link| link.name == trial) {
        here.remove_link(trial.index)?;
    }
    let groups = |all: &[Container]| all.iter().map(group).collect::<Result<Vec<_>>>();
    let places = Places {
        boot: boot()?,
        port: UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?
            .local_addr()?
            .port(),
        bridge: bridge.name.clone(),
        cables: cables.iter().map(|cable| cable.name.clone()).collect(),
        leaving: groups(&facts.leave)?,
        staying: groups(&facts.stay)?,
    };
    for path in places.leaving.iter().chain(&places.staying) {
        Group::open(path).context("no way to stop a container")?;
    }
    fs::write(place.join("places.new"), serde_json::to_vec(&places)?)?;
    fs::rename(place.join("places.new"), place.join("places"))?;
    policies(&facts.leave, false)?;
    start(place)
}

/// Starts the half, away from whoever asked for it.
fn start(place: &Path) -> Result<()> {
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(place.join("log"))?;
    let mut half = Command::new(std::env::current_exe()?);
    half.arg("half").arg(place).arg("serve");
    half.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        half.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    half.spawn()?;
    let end = Instant::now() + Duration::from_secs(5);
    while UnixStream::connect(place.join("socket")).is_err() {
        ensure!(Instant::now() < end, "the half does not start");
        thread::sleep(TICK);
    }
    Ok(())
}

/// Gives the half an order, and answers what it says. One that has died is
/// started again, and finds its way by what is written.
pub fn ask(place: &Path, order: &str) -> Result<String> {
    if !place.join("places").exists() {
        return Ok("home".into()); // nothing has begun
    }
    let mut half = UnixStream::connect(place.join("socket")).or_else(|_| {
        start(place)?;
        Ok::<_, Error>(UnixStream::connect(place.join("socket"))?)
    })?;
    writeln!(half, "{order}")?;
    let mut answer = String::new();
    half.read_to_string(&mut answer)?;
    match answer.trim().strip_prefix("error: ") {
        Some(error) => bail!("{error}"),
        None => Ok(answer.trim().to_owned()),
    }
}

pub fn serve(place: &Path) -> Result<()> {
    // Of two, the second goes.
    let lock = File::create(place.join("lock"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    // Everything stands still while this one works: it has to live.
    let _ = fs::write("/proc/self/oom_score_adj", "-1000");
    let _ = fs::remove_file(place.join("socket"));
    let orders = UnixListener::bind(place.join("socket"))?;
    Half::open(place)?.run(&orders)
}

impl Half {
    /// Opens all that is needed later, so that nothing has to be looked for
    /// when time counts. What is no longer there is left out.
    fn open(place: &Path) -> Result<Self> {
        let facts: Facts = serde_json::from_slice(&fs::read(place.join("facts"))?)?;
        let places: Places = serde_json::from_slice(&fs::read(place.join("places"))?)?;
        let open = |all: &[PathBuf]| all.iter().flat_map(|path| Group::open(path)).collect();
        let phase = match fs::read_link(place.join("decision")) {
            Ok(stands) => Phase::Decided(stands.to_string_lossy().parse()?),
            Err(_) => Phase::Whole,
        };
        let mut half = Self {
            phase,
            away: Duration::ZERO,
            why: String::new(),
            here: Netlink::open()?,
            leaving: open(&places.leaving),
            staying: open(&places.staying),
            known_to_leaving: vec![],
            known_to_staying: vec![],
            copy: UdpSocket::bind((Ipv4Addr::UNSPECIFIED, places.port))?,
            waiting: vec![],
            patient: false,
            place: place.to_owned(),
            facts,
            places,
        };
        half.copy.set_nonblocking(true)?;
        if half.places.boot == boot()? {
            half.meet()?;
        }
        if let Phase::Decided(stands) = half.phase {
            half.carry_out(stands); // who decided it may not have come to it
        }
        Ok(half)
    }

    /// Opens the networks of all containers.
    fn meet(&mut self) -> Result<()> {
        let own = |one: &Container| -> Result<Vec<Ipv4Addr>> {
            Ok(netlink::inside(one.process, || {
                let mut there = Netlink::open()?;
                let links = there.links()?;
                let addresses = links.iter().map(|link| there.address(link.index));
                addresses.collect::<std::io::Result<Vec<_>>>()
            })?
            .into_iter()
            .flatten()
            .filter(|address| !address.is_loopback())
            .collect())
        };
        let mut gone = vec![];
        for one in &self.facts.leave {
            gone.extend(own(one)?);
        }
        let open = |one: &Container| netlink::inside(one.process, Netlink::open);
        for one in &self.facts.leave {
            self.known_to_leaving.push(Known {
                network: open(one)?,
                only: None,
                forgotten: vec![],
            });
        }
        let itself = Netlink::open()?;
        let others = self.facts.stay.iter().map(open);
        for network in others.chain([Ok(itself)]) {
            self.known_to_staying.push(Known {
                network: network?,
                only: Some(gone.clone()),
                forgotten: vec![],
            });
        }
        Ok(())
    }

    fn links(&mut self) -> Result<Vec<Link>> {
        Ok(self.here.links()?)
    }

    fn run(mut self, orders: &UnixListener) -> Result<()> {
        // An address that changes tells the copy that it is one.
        let changes = Netlink::listening(libc::RTMGRP_IPV4_IFADDR)?;
        loop {
            let ready = wait(
                &[
                    orders.as_raw_fd(),
                    self.copy.as_raw_fd(),
                    changes.as_raw_fd(),
                ],
                TICK * if matches!(self.phase, Phase::Asks(_)) {
                    1
                } else {
                    5
                },
            );
            changes.drain();
            if let Err(error) = self.look() {
                eprintln!("{error:#}");
            }
            if ready[1] {
                self.listen();
            }
            if ready[0]
                && let Ok((mut from, _)) = orders.accept()
            {
                let mut order = String::new();
                let _ = from.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = BufReader::new(&from).read_line(&mut order);
                let order = order.trim();
                if order == "wait" && !matches!(self.phase, Phase::Decided(_)) {
                    self.waiting.push(from);
                    continue;
                }
                let answer = self.obey(order);
                let _ = match &answer {
                    Ok(answer) => write!(from, "{answer}"),
                    Err(error) => write!(from, "error: {error:#}"),
                };
                if order == "end" {
                    return Ok(());
                }
            }
        }
    }

    /// What has changed by itself: the machine's address, or the time.
    fn look(&mut self) -> Result<()> {
        match &self.phase {
            Phase::Still {
                since,
                carried: before,
                original,
            } => {
                let late = since.elapsed() >= Duration::from_secs(self.facts.patience);
                let original = *original || before.is_some() && *before == carried();
                let links = self.links()?;
                let card = links.iter().find(|link| link.name == self.facts.card);
                let address = match card {
                    Some(card) => self.here.address(card.index)?,
                    None => None,
                };
                if address.is_some_and(|own| own != self.facts.address) {
                    let says = match self.arrive(&links) {
                        Ok(()) => "hello".into(),
                        Err(error) => format!("no {error:#}"),
                    };
                    self.say(&says);
                    self.phase = Phase::Asks(says);
                } else if late && original {
                    self.decide(Decision::Home);
                }
            }
            Phase::Asks(what) => self.say(what),
            _ if self.patient => self.ask_patiently(false)?,
            _ => {}
        }
        Ok(())
    }

    /// For how long the kernel asks for a hardware address. By default it
    /// gives up after three seconds, and tells programs that nobody is there.
    fn ask_patiently(&mut self, patient: bool) -> Result<()> {
        self.patient = patient;
        let times = if patient { 60 } else { 3 };
        let stay = self.facts.stay.iter().map(|one| one.process);
        for process in stay.chain([std::process::id()]) {
            netlink::inside(process, || {
                for link in Netlink::open()?.links()? {
                    let path = format!("/proc/sys/net/ipv4/neigh/{}/mcast_solicit", link.name);
                    fs::write(path, times.to_string())?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn say(&self, what: &str) {
        let to = (self.facts.address, self.places.port);
        // It is said again until there is an answer.
        let _ = self
            .copy
            .send_to(format!("{} {what}", self.facts.word).as_bytes(), to);
    }

    /// What the other half says.
    fn listen(&mut self) {
        let mut buffer = [0; 1024];
        while let Ok((length, from)) = self.copy.recv_from(&mut buffer) {
            let said = String::from_utf8_lossy(&buffer[..length]).into_owned();
            let (Some((word, said)), SocketAddr::V4(from)) = (said.split_once(' '), from) else {
                continue;
            };
            if word != self.facts.word {
                continue;
            }
            let mut answer = None;
            match (said, &self.phase) {
                // The original, to a copy.
                ("hello", Phase::Still { .. }) => answer = Some("hello"),
                ("arrived", Phase::Still { .. }) => {
                    self.decide(Decision::Moved(*from.ip()));
                }
                (said, Phase::Still { .. }) if said.starts_with("no ") => {
                    said["no ".len()..].clone_into(&mut self.why);
                    self.decide(Decision::Home);
                }
                // The copy, to the original.
                ("hello", Phase::Asks(what)) if what == "hello" => {
                    self.say("arrived");
                    self.phase = Phase::Asks("arrived".into());
                }
                ("yours", Phase::Asks(_)) => self.wake(),
                ("home", Phase::Asks(_)) => self.phase = Phase::Sleeps,
                _ => {}
            }
            if let Phase::Decided(stands) = self.phase {
                answer = Some(match stands {
                    Decision::Moved(to) if to == *from.ip() => "yours",
                    _ => "home",
                });
            }
            if let Some(answer) = answer {
                let answer = format!("{word} {answer}");
                let _ = self.copy.send_to(answer.as_bytes(), from);
            }
        }
    }

    /// Orders from outside the machine.
    fn obey(&mut self, order: &str) -> Result<String> {
        match (order, &mut self.phase) {
            ("still", Phase::Whole) => {
                if let Err(error) = self.still() {
                    self.decide(Decision::Home);
                    return Err(error);
                }
                Ok("still".into())
            }
            // The rest goes on. Only the original is ever told so.
            ("thaw", phase @ (Phase::Still { .. } | Phase::Decided(_))) => {
                if let Phase::Still { original, .. } = phase {
                    *original = true;
                }
                freeze(&mut self.staying, false)?;
                Ok("thawed".into())
            }
            ("wait" | "home", Phase::Decided(_)) => Ok(self.stands()),
            // Whoever asks gives up. After another start of the machine this
            // half does not know whether it had decided: the copy may.
            ("home", _) if self.places.boot != boot()? => Ok("restarted".into()),
            ("home", Phase::Whole | Phase::Still { .. }) => {
                self.decide(Decision::Home);
                Ok(self.stands())
            }
            // The copy has been asked.
            (order, Phase::Whole) if order.starts_with("so: ") => {
                self.decide(order["so: ".len()..].parse()?);
                Ok(self.stands())
            }
            ("wake", Phase::Asks(_) | Phase::Awake) => {
                self.wake();
                Ok("awake".into())
            }
            ("awake?", phase) => Ok(matches!(phase, Phase::Awake).to_string()),
            ("part", Phase::Decided(Decision::Moved(_))) => {
                self.leave()?;
                Ok("parted".into())
            }
            ("part", Phase::Awake) => {
                let there = Command::new("docker")
                    .args(["ps", "-aq", "--no-trunc"])
                    .output()?;
                let there = String::from_utf8_lossy(&there.stdout).into_owned();
                let mut stay = self.facts.stay.clone();
                stay.retain(|one| there.contains(&one.id));
                docker(&["update", "--restart=no"], &stay)?;
                docker(&["rm", "-f"], &stay)?;
                policies(&self.facts.leave, true)?;
                Ok("parted".into())
            }
            ("end", _) => {
                fs::remove_dir_all(&self.place)?;
                Ok("ended".into())
            }
            _ => bail!("not now: {order}"),
        }
    }

    /// What has been decided, after how many milliseconds, and why.
    fn stands(&self) -> String {
        match self.phase {
            Phase::Decided(stands) => {
                format!("{stands} {} {}", self.away.as_millis(), self.why)
            }
            _ => String::new(),
        }
    }

    /// Stops everything, with the cables of those that leave pulled first: a
    /// kernel answers for its programs even while they stand still.
    fn still(&mut self) -> Result<()> {
        self.ask_patiently(true)?;
        self.phase = Phase::Still {
            since: Instant::now(),
            carried: carried(),
            original: false,
        };
        self.plug(false)?;
        let known = self.known_to_staying.iter_mut();
        for one in known.chain(&mut self.known_to_leaving) {
            one.forget()?;
        }
        freeze(&mut self.leaving, true)?;
        freeze(&mut self.staying, true)?;
        let end = Instant::now() + Duration::from_secs(2);
        while !(all_still(&mut self.leaving)? && all_still(&mut self.staying)?) {
            ensure!(Instant::now() < end, "not everything stands still");
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn plug(&mut self, plugged: bool) -> Result<()> {
        for link in self.links()? {
            if self.places.cables.contains(&link.name) {
                self.here.set_cable(link.index, plugged)?;
            }
        }
        Ok(())
    }

    /// Puts our end of the tunnel in the place of the cables.
    fn tunnel(&mut self, to: Ipv4Addr) -> Result<()> {
        let name = format!("cleave-{:x}", self.facts.tunnel);
        let links = self.links()?;
        if links.iter().any(|link| link.name == name) {
            return Ok(());
        }
        let bridge = links.iter().find(|link| link.name == self.places.bridge);
        let bridge = bridge.context("the bridge is gone")?;
        Ok(self.here.add_tunnel(&name, self.facts.tunnel, to, bridge)?)
    }

    /// The one decision, and what follows from it.
    fn decide(&mut self, choice: Decision) {
        let link = self.place.join("decision");
        let _ = symlink(choice.to_string(), &link);
        // If it cannot even be written nobody has moved.
        let stands = fs::read_link(&link).ok();
        let stands = stands.and_then(|stands| stands.to_string_lossy().parse().ok());
        let stands = stands.unwrap_or(Decision::Home);
        if let Phase::Still { since, .. } = self.phase {
            self.away = since.elapsed();
        }
        self.phase = Phase::Decided(stands);
        self.carry_out(stands);
        let stands = self.stands();
        for mut one in self.waiting.drain(..) {
            let _ = write!(one, "{stands}");
        }
    }

    /// What follows from the decision; it may have been done before.
    fn carry_out(&mut self, stands: Decision) {
        let done = match stands {
            Decision::Home => self.go_on(),
            // There is a copy: it has long been made, and the rest may go on.
            Decision::Moved(to) => {
                let tunnel = self.tunnel(to);
                freeze(&mut self.staying, false).and(tunnel)
            }
        };
        if let Err(error) = done {
            eprintln!("{stands}: {error:#}");
        }
        for one in &mut self.known_to_staying {
            one.remember();
        }
    }

    /// Everything goes on where it was.
    fn go_on(&mut self) -> Result<()> {
        let plugged = self.plug(true);
        freeze(&mut self.leaving, false)?;
        freeze(&mut self.staying, false)?;
        for one in &mut self.known_to_leaving {
            one.remember();
        }
        policies(&self.facts.leave, true)?;
        if self.places.boot != boot()? {
            docker(&["start"], &self.facts.leave)?;
        }
        plugged
    }

    /// In the copy: takes the place of those that leave.
    fn arrive(&mut self, links: &[Link]) -> Result<()> {
        ensure!(
            all_still(&mut self.leaving)? && all_still(&mut self.staying)?,
            "something runs in the copy"
        );
        self.nobody_else()?;
        let bridge = links.iter().find(|link| link.name == self.places.bridge);
        let bridge = bridge.context("the copy has no bridge")?;
        for port in links
            .iter()
            .filter(|link| link.master == Some(bridge.index))
        {
            if !self.places.cables.contains(&port.name) {
                self.here.set_cable(port.index, false)?;
            }
        }
        // The bridge's addresses are the original's, beyond the tunnel.
        self.here.remove_addresses(bridge.index)?;
        self.here.set_mac(bridge.index, ELSEWHERE)?;
        for filter in ["iptables", "ip6tables"] {
            let filter = format!("/proc/sys/net/bridge/bridge-nf-call-{filter}");
            if Path::new(&filter).exists() {
                fs::write(filter, "0")?;
            }
        }
        self.tunnel(self.facts.address)?;
        self.plug(true)
    }

    /// A container that came after `prepare` would run in both halves.
    fn nobody_else(&self) -> Result<()> {
        let known: Vec<_> = self
            .places
            .leaving
            .iter()
            .chain(&self.places.staying)
            .collect();
        for parent in known.iter().filter_map(|path| path.parent()) {
            for entry in fs::read_dir(parent)? {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let id = name
                    .split(|c: char| !c.is_ascii_hexdigit())
                    .any(|part| part.len() == 64);
                ensure!(
                    !id || !path.is_dir() || known.contains(&&path),
                    "a container has come meanwhile: {name}"
                );
            }
        }
        Ok(())
    }

    fn wake(&mut self) {
        if let Err(error) = freeze(&mut self.leaving, false) {
            eprintln!("waking: {error:#}");
        }
        self.phase = Phase::Awake;
        for one in &mut self.known_to_leaving {
            one.remember();
        }
    }

    /// In the original, when it is over: Docker shall know that they stand
    /// still. It can pause only what runs, so they are stopped first, and run
    /// no instruction in between.
    fn leave(&mut self) -> Result<()> {
        if self.places.boot != boot()? {
            return Ok(()); // they have not been started again
        }
        for group in &self.places.leaving {
            stop_all(group)?;
        }
        freeze(&mut self.leaving, false)?;
        let paused = docker(&["pause"], &self.facts.leave);
        match paused {
            Err(error) if !error.to_string().contains("already paused") => Err(error),
            _ => freeze(&mut self.leaving, true),
        }
    }
}

fn freeze(groups: &mut [Group], still: bool) -> Result<()> {
    groups.iter_mut().try_for_each(|group| group.freeze(still))
}

fn all_still(groups: &mut [Group]) -> Result<bool> {
    for group in groups {
        if !group.is_still()? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Sends SIGSTOP to every process of a cgroup and of those in it.
fn stop_all(group: &Path) -> Result<()> {
    for process in fs::read_to_string(group.join("cgroup.procs"))?.lines() {
        // SAFETY: kill has no conditions.
        unsafe { libc::kill(process.parse()?, libc::SIGSTOP) };
    }
    for entry in fs::read_dir(group)?.flatten() {
        if entry.path().is_dir() {
            stop_all(&entry.path())?;
        }
    }
    Ok(())
}

/// Waits until one of them has something to say, and tells which.
fn wait(all: &[i32], patience: Duration) -> Vec<bool> {
    let mut all: Vec<_> = all
        .iter()
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let patience = i32::try_from(patience.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: as many descriptors as is said.
    unsafe { libc::poll(all.as_mut_ptr(), all.len() as libc::nfds_t, patience) };
    all.iter().map(|one| one.revents != 0).collect()
}
