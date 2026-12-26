//! What runs inside the machine, and after the copy in both halves of it.
//!
//! In the original it pulls the cables of the containers that leave, stops
//! everything for the instant of the copy, and lets the rest go on. In the
//! copy it wakes those that left, at the far end of a tunnel that takes the
//! place of their cables. Which half does what is decided in protocol.rs; here
//! is how it is done. What comes afterwards, until the two machines part, is in
//! joined.rs.

mod joined;

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::container::{Container, all_still, docker, freeze, policies};
use crate::netlink::{self, Link, Mac, Neighbour, Netlink, TUNNEL_HEADS, Tunnel, Wire};
use crate::protocol::{Act, Decision, Event, Phase, Word};
use joined::Joined;

const TICK: Duration = Duration::from_millis(10);

/// What both halves know, from outside.
#[derive(Serialize, Deserialize, Clone)]
pub struct Facts {
    /// No other cut's halves answer to it.
    pub word: String,
    /// The original's own address, and the card that has it.
    pub address: Ipv4Addr,
    pub card: String,
    /// The number of the containers' tunnel. That of the line on which the
    /// halves speak differs from it in the last bit.
    pub tunnel: u32,
    /// Seconds from standing still until the original goes on by itself.
    pub patience: u64,
    pub leave: Vec<Container>,
    pub stay: Vec<Container>,
    /// Those that are paused, and stay so in both halves.
    pub asleep: Vec<Container>,
    /// What Docker calls the network of those that leave, and the addresses
    /// that containers have there.
    pub network: String,
    pub taken: Vec<Ipv4Addr>,
}

/// Where in the machine everything is; found once, before anything is touched.
#[derive(Serialize, Deserialize)]
struct Places {
    boot: String,
    bridge: String,
    /// The largest packet there, as long as it has no tunnel.
    mtu: u32,
    /// The bridge's address, and how many bits of it are the network's.
    network: Option<(Ipv4Addr, u8)>,
    cables: Vec<String>,
    /// Their cgroups.
    leaving: Vec<PathBuf>,
    staying: Vec<PathBuf>,
    sleeping: Vec<PathBuf>,
    /// The port of the machines' doors, once they have parted.
    door: u16,
    /// Addresses of the containers' network: for the original's door, for the
    /// copy itself, and for the copy's door. As long as the two are joined all
    /// of them are on one network.
    given: Option<[Ipv4Addr; 3]>,
    /// All that are known to be taken there, also in machines that this one is
    /// joined to.
    taken: Vec<Ipv4Addr>,
    /// Which of the bridge's packets go through the machine's own filters.
    filtered: Vec<(PathBuf, String)>,
}

/// The hardware address of what is a machine's own among the two halves, of
/// which it tells the machine's address.
fn mac(own: Ipv4Addr) -> Mac {
    let [a, b, c, d] = own.octets();
    [0x02, 0xc1, a, b, c, d]
}

fn whose([_, _, a, b, c, d]: Mac) -> Ipv4Addr {
    Ipv4Addr::new(a, b, c, d)
}

/// How the names of all our tunnels begin.
const TUNNELS: &str = "cleave-";

/// What a tunnel with this number is called.
fn name(tunnel: u32) -> String {
    format!("{TUNNELS}{tunnel:x}")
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
    fn new(network: Netlink, only: Option<&Vec<Ipv4Addr>>) -> Self {
        Self {
            network,
            only: only.cloned(),
            forgotten: vec![],
        }
    }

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

/// How often this machine was carried on from a saved state. Virtax writes it
/// into the memory of a copy before the first instruction runs there, so that
/// nobody in the copy can look too early. A page of another version may mean
/// something else, and is as good as none.
fn carried() -> Option<u64> {
    let memory = std::env::var_os("CLEAVE_MEMORY").unwrap_or_else(|| "/dev/mem".into());
    let mut page = [0; 24]; // a name, a version, why, and how often
    let page_at = 0xd0000;
    File::open(memory)
        .and_then(|memory| memory.read_exact_at(&mut page, page_at))
        .ok()?;
    let often = <[u8; 8]>::try_from(&page[16..]).ok()?;
    let known = page.starts_with(b"virtaxcb") && page[8..12] == 1_u32.to_ne_bytes();
    known.then(|| u64::from_ne_bytes(often))
}

/// Where the decision is written, once: a block of the disk that has been there
/// since `prepare`, so that writing it needs nothing else to be written.
struct Record {
    file: File,
    written: Option<Decision>,
}

#[repr(align(4096))]
struct Block([u8; 4096]);

impl Record {
    fn make(place: &Path) -> Result<()> {
        let file = File::create(place.join("decision"))?;
        file.write_all_at(&[0; 4096], 0)?;
        Ok(file.sync_all()?)
    }

    fn open(place: &Path) -> Result<Self> {
        let path = place.join("decision");
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        let direct = options
            .clone()
            .custom_flags(libc::O_DSYNC | libc::O_DIRECT)
            .open(&path);
        // Not every file system can write past its cache.
        let file = direct.or_else(|_| options.custom_flags(libc::O_DSYNC).open(&path))?;
        let mut block = Block([0; 4096]);
        file.read_exact_at(&mut block.0, 0)?;
        let text = String::from_utf8_lossy(&block.0);
        let written = text.trim_end_matches('\0').parse().ok();
        Ok(Self { file, written })
    }

    /// Writes the decision, unless there is one, and gives the one that stands.
    /// It is safe on the disk when this comes back.
    fn write(&mut self, choice: Decision) -> Decision {
        if let Some(stands) = self.written {
            return stands;
        }
        let write = |decision: Decision| {
            let mut block = Block([0; 4096]);
            let text = decision.to_string();
            block.0[..text.len()].copy_from_slice(text.as_bytes());
            self.file.write_all_at(&block.0, 0)
        };
        let stands = match write(choice) {
            Ok(()) => choice,
            Err(error) => {
                // Nobody has heard of it, so nobody has moved.
                note!("the decision cannot be written: {error}");
                let _ = write(Decision::Home);
                Decision::Home
            }
        };
        self.written = Some(stands);
        stands
    }
}

pub struct Half {
    place: PathBuf,
    facts: Facts,
    places: Places,
    phase: Phase,
    record: Record,
    /// Since when they stand still, and how often the machine had been carried
    /// on by then.
    since: Option<(Instant, Option<u64>)>,
    /// For how long those that left stood still.
    away: Duration,
    /// Why they have not left.
    why: String,
    /// What was decided and has not been carried out, why, and since when.
    due: Option<(Act, String, Instant)>,
    here: Netlink,
    known_to_leaving: Vec<Known>,
    known_to_staying: Vec<Known>,
    /// To the other half.
    line: Option<Wire>,
    waiting: Vec<UnixStream>,
    /// The copy has taken the containers' place in the network.
    arrived: bool,
    /// Where the copy is that was made for this, and since when somebody says
    /// to be it.
    copy: Option<Ipv4Addr>,
    asked: Option<Instant>,
    /// All is over but the tunnel.
    joined: Option<Joined>,
}

fn boot() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")?)
}

fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<T> {
    let text = fs::read(path).with_context(|| format!("{}", path.display()))?;
    Ok(serde_json::from_slice(&text)?)
}

/// A line between the two halves, beside the containers' tunnel: another one of
/// the same kind, by the same port. So whoever is heard here has shown that the
/// tunnel will carry. The copy knows where the original is, which answers.
fn line(here: &mut Netlink, facts: &Facts, own: Ipv4Addr) -> Result<u32> {
    let number = facts.tunnel ^ 1;
    let name = name(number);
    here.tunnel(&Tunnel {
        name: &name,
        number,
        own,
        to: (own != facts.address).then_some(facts.address),
        mac: Some(mac(own)),
        bridge: None,
    })?;
    let links = here.links()?;
    let line = links.iter().find(|link| link.name == name);
    Ok(line.context("it is gone again")?.index)
}

/// Finds everything, and starts the half that stays when this ends.
pub fn prepare(place: &Path) -> Result<()> {
    // What another one has moved is not where this one would look for it. So
    // there is one at a time.
    let all = place.parent().context("no place")?;
    let gate = File::open(all)?;
    gate.lock()?;
    for other in fs::read_dir(all)?.flatten().map(|entry| entry.path()) {
        if joined::is_long_over(&other).unwrap_or(false) {
            fs::remove_dir_all(other)?;
        }
    }
    if let Some(other) = another(place)? {
        bail!(
            "another one is not over in this machine, {other}: `cleave settle` ends it, where it was begun"
        );
    }

    let facts: Facts = read(&place.join("facts"))?;
    for one in &facts.leave {
        if let Some(elsewhere) = one.lives_elsewhere() {
            bail!("{elsewhere}");
        }
    }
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
    let its = here.addresses()?;
    // An address alone, with no network, may still be there from an earlier one.
    let its = its
        .iter()
        .filter(|one| one.link == bridge.index && one.bits < 32);
    let network = its
        .map(|one| (one.own, one.bits))
        .find_map(|(own, bits)| Some((own?, bits)));
    let (mut taken, mut mtu) = (facts.taken.clone(), bridge.mtu);
    taken.extend(network.map(|(gateway, _)| gateway));
    for other in fs::read_dir(all)?.flatten() {
        let its = other.path().join("places");
        if other.path() != place && its.exists() {
            let its: Places = read(&its)?;
            taken.extend(its.taken);
            if its.bridge == bridge.name {
                mtu = its.mtu; // it has a tunnel already
            }
        }
    }
    let mut give = |(gateway, bits)| {
        let network = joined::network_of(gateway, bits);
        let free = free(network, bits, facts.tunnel, &taken).context("the network is full")?;
        taken.push(free);
        Ok::<_, Error>(free)
    };
    let given = match network {
        Some(network) => Some([give(network)?, give(network)?, give(network)?]),
        None => None,
    };
    let groups = |all: &[Container]| all.iter().map(Container::group).collect::<Result<_>>();
    // Of the others, some may have ended since they were found.
    let others = |all: &[Container]| {
        let there = all.iter().filter(|one| one.is_there());
        there.map(Container::group).collect::<Result<_>>()
    };
    let places = Places {
        boot: boot()?,
        bridge: bridge.name.clone(),
        mtu,
        network,
        given,
        taken,
        cables: cables.iter().map(|cable| cable.name.clone()).collect(),
        leaving: groups(&facts.leave)?,
        staying: others(&facts.stay)?,
        sleeping: others(&facts.asleep)?,
        door: joined::free_door()?,
        filtered: ["iptables", "ip6tables"]
            .map(|by| PathBuf::from(format!("/proc/sys/net/bridge/bridge-nf-call-{by}")))
            .into_iter()
            .filter_map(|path| fs::read_to_string(&path).ok().map(|is| (path, is)))
            .collect(),
    };
    Record::make(place)?;
    // Whether the kernel makes such a tunnel is asked now, and not later.
    let line = line(&mut here, &facts, facts.address)
        .context("the machine's kernel makes no VXLAN tunnel")?;
    let new = place.join("places.new");
    let written = fs::write(&new, serde_json::to_vec(&places)?)
        .and_then(|()| fs::rename(&new, place.join("places")));
    if let Err(error) = written {
        here.remove_link(line)?;
        return Err(error.into());
    }
    policies(&facts.leave, false)?;
    start(place)
}

/// The off other than this one that is on its way in this machine. One whose
/// two machines are only joined any more is not.
fn another(place: &Path) -> Result<Option<String>> {
    let all = fs::read_dir(place.parent().context("no place")?)?;
    let mut all = all.flatten().map(|entry| entry.path());
    let other = all.find(|other| {
        other != place && other.join("places").exists() && !other.join(joined::MARK).exists()
    });
    Ok(other.and_then(|other| Some(other.file_name()?.to_string_lossy().into_owned())))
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
    if joined::is_long_over(place)? {
        let stands = Record::open(place)?.written;
        fs::remove_dir_all(place)?;
        return Ok(stands.map_or("parted".into(), |stands| stands.to_string()));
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

/// What only helps, and is not to be in the way when it does not work.
fn try_to<T>(what: &str, done: Result<T>) -> Option<T> {
    done.map_err(|error| note!("{what}: {error:#}")).ok()
}

impl Half {
    /// Opens all that is needed later, so that nothing has to be looked for
    /// when time counts. What is no longer there is left out.
    fn open(place: &Path) -> Result<Self> {
        let record = Record::open(place)?;
        let (phase, acts) = Phase::begin(record.written);
        let mut half = Self {
            phase,
            record,
            since: None,
            away: Duration::ZERO,
            why: String::new(),
            due: None,
            here: Netlink::open()?,
            known_to_leaving: vec![],
            known_to_staying: vec![],
            line: None,
            waiting: vec![],
            arrived: false,
            copy: None,
            asked: None,
            joined: joined::read(place)?,
            place: place.to_owned(),
            facts: read(&place.join("facts"))?,
            places: read(&place.join("places"))?,
        };
        if half.joined.is_some() {
            return Ok(half);
        }
        let own = half.own()?.unwrap_or(half.facts.address);
        let line = half.speak_from(own);
        try_to("the line to the other half", line);
        if !half.restarted()? {
            half.meet()?;
        }
        half.act(acts);
        Ok(half)
    }

    /// Whether the machine has started again since all was found.
    fn restarted(&self) -> Result<bool> {
        Ok(self.places.boot != boot()?)
    }

    /// The machine's own address, now.
    fn own(&mut self) -> Result<Option<Ipv4Addr>> {
        let links = self.here.links()?;
        let card = links.iter().find(|link| link.name == self.facts.card);
        Ok(match card {
            Some(card) => self.here.address(card.index)?,
            None => None,
        })
    }

    /// Makes our end of the line, from this address.
    fn speak_from(&mut self, own: Ipv4Addr) -> Result<()> {
        let link = line(&mut self.here, &self.facts, own)?;
        if self.line.as_ref().is_none_or(|line| line.link != link) {
            self.line = Some(Wire::open(link)?);
        }
        Ok(())
    }

    /// Opens the networks of all containers. One that cannot be opened has to
    /// say again what is lost meanwhile, and is not in the way.
    fn meet(&mut self) -> Result<()> {
        let open = |all: &[Container]| -> Vec<Netlink> {
            let there = all.iter().filter(|one| one.is_there());
            let open = there.map(|one| {
                let network = netlink::inside(one.process, Netlink::open);
                network.with_context(|| format!("the network of {}", one.name))
            });
            open.filter_map(|one| try_to("while everything stands still", one))
                .collect()
        };
        let mut leaving = open(&self.facts.leave);
        let staying = open(&self.facts.stay);
        let mut gone = vec![];
        for network in &mut leaving {
            let its = network.addresses()?.into_iter().filter_map(|one| one.own);
            gone.extend(its.filter(|address| !address.is_loopback()));
        }
        let known = |network| Known::new(network, Some(&gone));
        self.known_to_staying = staying.into_iter().map(known).collect();
        self.known_to_staying.push(known(Netlink::open()?));
        let all = leaving.into_iter().map(|network| Known::new(network, None));
        self.known_to_leaving = all.collect();
        Ok(())
    }

    fn run(mut self, orders: &UnixListener) -> Result<()> {
        // An address that changes tells the copy that it is one.
        let changes = Netlink::listening(libc::RTMGRP_IPV4_IFADDR)?;
        loop {
            let ready = wait(
                &[
                    orders.as_raw_fd(),
                    changes.as_raw_fd(),
                    self.line.as_ref().map_or(-1, Wire::as_raw_fd),
                ],
                TICK * match self.phase {
                    _ if self.joined.is_some() => 100,
                    Phase::Asks(_) => 1,
                    _ => 5,
                },
            );
            changes.drain();
            if self.joined.is_some() {
                if self.watch() {
                    self.linger();
                    return Ok(());
                }
            } else if let Err(error) = self.look() {
                note!("{error:#}");
            }
            if ready[2] {
                self.listen();
            }
            if ready[0]
                && let Ok((mut from, _)) = orders.accept()
            {
                let mut order = String::new();
                let _ = from.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = BufReader::new(&from).read_line(&mut order);
                let order = order.trim();
                if let Some(copy) = order.strip_prefix("wait")
                    && !matches!(self.phase, Phase::Decided(_))
                {
                    self.copy = copy.trim().parse().ok();
                    self.waiting.push(from);
                    continue;
                }
                let answer = self.obey(order);
                let _ = match &answer {
                    Ok(answer) => write!(from, "{answer}"),
                    Err(error) => write!(from, "error: {error:#}"),
                };
                drop(from); // that was all
                if order == "part" && answer.is_ok() {
                    self.linger();
                    return Ok(());
                }
                if order == "end" && answer.is_ok() {
                    return Ok(());
                }
            }
        }
    }

    /// Something happens, and what the protocol says is done.
    fn happens(&mut self, event: Event) {
        let acts = self.phase.on(event);
        self.act(acts);
    }

    fn act(&mut self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Stop => {
                    if let Err(error) = self.stop() {
                        self.why = format!("{error:#}");
                        self.happens(Event::GiveUp);
                    }
                }
                Act::Decide(choice) => {
                    let stands = self.record.write(choice);
                    if let Some((since, _)) = self.since {
                        self.away = since.elapsed();
                    }
                    self.happens(Event::Stands(stands));
                    let stands = self.stands();
                    for mut one in self.waiting.drain(..) {
                        let _ = write!(one, "{stands}");
                    }
                }
                Act::Say(word, to) => {
                    let to = mac(to.unwrap_or(self.facts.address));
                    let word = format!("{} {word}", self.facts.word);
                    // It is said again until there is an answer.
                    if let Some(line) = &self.line {
                        let _ = line.say(to, word.as_bytes());
                    }
                }
                Act::GoOn | Act::LetGo(_) | Act::Take => {
                    self.due = Some((act, String::new(), Instant::now()));
                    let _ = self.carry_out();
                }
            }
        }
    }

    /// Does what has been decided. There is no way back: what does not work
    /// stays due, and is tried again until it does.
    fn carry_out(&mut self) -> Result<()> {
        let Some((act, before, _)) = self.due.clone() else {
            return Ok(());
        };
        let (what, done) = match act {
            Act::GoOn => ("going on", self.go_on()),
            Act::LetGo(to) => ("letting go", self.let_go(to)),
            _ => ("taking them", self.take()),
        };
        self.due = None;
        let done = done.context(what);
        if let Err(error) = &done {
            let why = format!("{error:#}");
            if why != before {
                note!("{why}");
            }
            self.due = Some((act, why, Instant::now()));
        }
        done
    }

    /// What has changed by itself: the machine's address, or the time.
    fn look(&mut self) -> Result<()> {
        if matches!(self.phase, Phase::Still { .. }) {
            let own = self.own()?;
            if let Some(own) = own.filter(|own| *own != self.facts.address) {
                let line = self.speak_from(own); // whatever there will be to say
                let taken = line.and_then(|()| self.nobody_runs());
                let taken = taken.and_then(|()| self.arrive(own));
                let taken = taken.map_err(|error| format!("{error:#}"));
                self.happens(Event::Carried(taken));
            } else if let Some((since, before)) = self.since
                && since.elapsed() >= Duration::from_secs(self.facts.patience)
            {
                let original = before.is_some() && before == carried();
                self.happens(Event::Late { original });
            }
        }
        self.happens(Event::Again);
        if let Some((_, _, since)) = &self.due
            && since.elapsed() >= Duration::from_secs(1)
        {
            let _ = self.carry_out(); // it has said why
        }
        Ok(())
    }

    /// For how long the kernel asks for a hardware address. By default it
    /// gives up after three seconds, and tells programs that nobody is there.
    fn ask_patiently(&self, patient: bool) -> Result<()> {
        let times = if patient { "60" } else { "3" };
        let all = self.facts.leave.iter().chain(&self.facts.stay);
        let all = all.filter(|one| one.is_there()).map(|one| one.process);
        for process in all.chain([std::process::id()]) {
            let done = netlink::inside(process, || {
                for link in Netlink::open()?.links()? {
                    let path = format!("/proc/sys/net/ipv4/neigh/{}/mcast_solicit", link.name);
                    fs::write(path, times)?;
                }
                Ok(())
            });
            match done {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// What the other half says.
    fn listen(&mut self) {
        while let Some((said, from)) = self.line.as_ref().and_then(Wire::hear) {
            let from = whose(from);
            // Somebody may have copied the machine for himself, just now. If
            // nobody comes to say which copy it is, it is this one.
            if matches!(self.phase, Phase::Still { .. }) && self.copy != Some(from) {
                let asked = self.asked.get_or_insert_with(Instant::now);
                if self.copy.is_some() || asked.elapsed() < Duration::from_secs(1) {
                    continue;
                }
            }
            let said = String::from_utf8_lossy(&said).into_owned();
            if let Some((secret, word)) = said.split_once(' ')
                && secret == self.facts.word
                && let Ok(word) = word.parse()
            {
                if let (Word::No(why), Phase::Still { .. }) = (&word, &self.phase) {
                    self.why.clone_from(why);
                }
                self.happens(Event::Heard(word, from));
            }
        }
    }

    /// Orders from outside the machine.
    fn obey(&mut self, order: &str) -> Result<String> {
        if self.joined.is_some() {
            return self.obey_joined(order);
        }
        let (order, other) = order.split_once(' ').unwrap_or((order, ""));
        match (order, &self.phase) {
            ("still", Phase::Whole) => {
                self.happens(Event::Begin);
                ensure!(matches!(self.phase, Phase::Still { .. }), "{}", self.why);
                Ok("still".into())
            }
            // The rest goes on. Only the original is ever told so.
            ("thaw", Phase::Still { .. } | Phase::Decided(_)) => {
                self.happens(Event::Original);
                freeze(&self.places.staying, false)?;
                Ok("thawed".into())
            }
            ("home", Phase::Whole | Phase::Still { .. }) => {
                self.happens(Event::GiveUp);
                Ok(self.stands())
            }
            ("wait" | "home", Phase::Decided(_)) => Ok(self.stands()),
            ("wake", Phase::Asks(_) | Phase::Whole | Phase::Awake) => {
                self.happens(Event::Wake);
                self.carry_out()?;
                Ok("awake".into())
            }
            ("keep", Phase::Decided(Decision::Moved(_)) | Phase::Awake) => {
                self.carry_out()?;
                self.keep(other)
            }
            ("join", Phase::Decided(Decision::Moved(_)) | Phase::Awake) => {
                self.be_quiet()?;
                self.join()?;
                Ok("joined".into())
            }
            ("end", Phase::Decided(Decision::Home)) => {
                self.be_quiet()?;
                fs::remove_dir_all(&self.place)?;
                Ok("ended".into())
            }
            _ => bail!("not now: {order}"),
        }
    }

    /// What is only there for the crossing goes.
    fn be_quiet(&mut self) -> Result<()> {
        self.carry_out()?;
        self.ask_patiently(false)?; // by now everybody has been found
        if let Some(line) = self.line.take() {
            let removed = self.here.remove_link(line.link);
            try_to("removing the line", removed.map_err(Error::from));
        }
        Ok(())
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
    fn stop(&mut self) -> Result<()> {
        self.ask_patiently(true)?;
        self.since = Some((Instant::now(), carried()));
        self.plug(false)?;
        let known = self.known_to_staying.iter_mut();
        for one in known.chain(&mut self.known_to_leaving) {
            one.forget()?;
        }
        freeze(&self.places.leaving, true)?;
        freeze(&self.places.staying, true)?;
        let end = Instant::now() + Duration::from_secs(2);
        while !self.all_still()? {
            ensure!(Instant::now() < end, "not everything stands still");
            thread::sleep(Duration::from_millis(1));
        }
        for one in &self.facts.leave {
            ensure!(one.is_there(), "{} has ended or started anew", one.name);
        }
        Ok(())
    }

    fn all_still(&self) -> Result<bool> {
        let Places {
            leaving,
            staying,
            sleeping,
            ..
        } = &self.places;
        Ok(all_still(leaving)? && all_still(staying)? && all_still(sleeping)?)
    }

    fn plug(&mut self, plugged: bool) -> Result<()> {
        for link in self.here.links()? {
            if self.places.cables.contains(&link.name) {
                self.here.set_cable(link.index, plugged)?;
            }
        }
        Ok(())
    }

    /// Puts our end of the tunnel in the place of the cables.
    fn tunnel(&mut self, bridge: &Link, own: Ipv4Addr, to: Ipv4Addr) -> Result<()> {
        self.here.tunnel(&Tunnel {
            name: &name(self.facts.tunnel),
            number: self.facts.tunnel,
            own,
            to: Some(to),
            mac: None,
            bridge: Some((bridge.index, self.places.mtu)),
        })?;
        // Not every packet fits into it. A container is told so by the tunnel.
        // Whoever comes from outside would not be: what the tunnel says does
        // not find the way back through the machine. So the machine says it,
        // before it lets the packet onto the bridge.
        let addresses = self.here.addresses()?;
        let with_it = |link: &&Link| {
            let mut its = addresses.iter().filter(|one| one.link == link.index);
            its.any(|one| one.own == Some(own))
        };
        let links = self.here.links()?;
        let carries = links.iter().filter(with_it).map(|link| link.mtu).min();
        let fits = carries.map_or(u32::MAX, |mtu| mtu.saturating_sub(TUNNEL_HEADS));
        if fits < bridge.mtu {
            self.here.set_mtu(bridge.index, fits)?;
        }
        Ok(())
    }

    /// The rest goes on, with those that left at the far end of the tunnel.
    fn let_go(&mut self, to: Ipv4Addr) -> Result<()> {
        let links = self.here.links()?;
        let bridge = links.iter().find(|link| link.name == self.places.bridge);
        let tunnel = match bridge {
            Some(bridge) => self.tunnel(bridge, self.facts.address, to),
            None => Ok(()), // somebody has removed the network, and all that was on it
        };
        freeze(&self.places.staying, false)?;
        for one in &mut self.known_to_staying {
            one.remember();
        }
        tunnel
    }

    /// Everything goes on where it was.
    fn go_on(&mut self) -> Result<()> {
        let plugged = self.plug(true);
        let gone_on = freeze(&self.places.leaving, false);
        freeze(&self.places.staying, false)?;
        let all = self.known_to_staying.iter_mut();
        for one in all.chain(&mut self.known_to_leaving) {
            one.remember();
        }
        policies(&self.facts.leave, true)?;
        if self.restarted()? {
            docker(&["start"], &self.facts.leave)?;
        }
        gone_on.and(plugged)
    }

    /// In the copy: takes the place of those that leave. It may be done again.
    fn arrive(&mut self, own: Ipv4Addr) -> Result<()> {
        let old = self.facts.address;
        ensure!(own != old, "this is the original");
        let links = self.here.links()?;
        let bridge = links.iter().find(|link| link.name == self.places.bridge);
        let bridge = bridge.context("the copy has no bridge")?;
        let tunnel = name(self.facts.tunnel);
        for port in &links {
            let known = port.name == tunnel || self.places.cables.contains(&port.name);
            if port.master == Some(bridge.index) && !known {
                self.here.set_cable(port.index, false)?;
            }
        }
        // The bridge's addresses are the original's, beyond the tunnel. So is
        // the machine's old one, wherever it is kept.
        self.here
            .remove_addresses(|one| one.link == bridge.index || one.own == Some(old))?;
        self.here.set_mac(bridge.index, mac(own))?;
        for (filter, _) in &self.places.filtered {
            fs::write(filter, "0")?;
        }
        self.tunnel(bridge, own, old)?;
        self.plug(true)?;
        self.arrived = true;
        Ok(())
    }

    /// In the copy: everything stands still, as the original has left it.
    fn nobody_runs(&self) -> Result<()> {
        ensure!(self.all_still()?, "something runs in the copy");
        // A container that came after `prepare` would run in both halves.
        let places = &self.places;
        let known = [&*places.leaving, &places.staying, &places.sleeping].concat();
        for parent in known.iter().filter_map(|path| path.parent()) {
            for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let mut words = name.split(|c: char| !c.is_ascii_hexdigit());
                ensure!(
                    !words.any(|id| id.len() == 64) || !path.is_dir() || known.contains(&path),
                    "a container has come meanwhile: {name}"
                );
            }
        }
        Ok(())
    }

    /// In the copy: they run here from now on.
    fn take(&mut self) -> Result<()> {
        if self.restarted()? {
            // They come back as after any crash, but nobody's connections.
            return docker(&["start"], &self.facts.leave);
        }
        if !self.arrived {
            let own = self.own()?.context("the copy has no address")?;
            self.arrive(own)?;
        }
        freeze(&self.places.leaving, false)?;
        for one in &mut self.known_to_leaving {
            one.remember();
        }
        Ok(())
    }
}

/// An address of a network that Docker has given to nobody: from the upper
/// half, where it comes last, and by a number that nobody else has, since
/// another one may ask in a machine that is joined to this one by others.
fn free(network: u32, bits: u8, number: u32, taken: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    let size = 1_u32.checked_shl(32 - u32::from(bits))?;
    let last = size.checked_sub(2).filter(|last| *last > 0)?; // the very last is everybody's
    let first = last - number % (size / 2);
    let all = (1..=first).rev().chain((first + 1..=last).rev());
    all.map(|host| Ipv4Addr::from(network + host))
        .find(|address| !taken.contains(address))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_given_that_nobody_has() {
        let network = u32::from(Ipv4Addr::new(172, 18, 0, 0));
        let mut taken = vec![Ipv4Addr::new(172, 18, 0, 1)];
        let first = free(network, 29, 3, &taken).unwrap();
        assert!(first >= Ipv4Addr::new(172, 18, 0, 3), "from the upper half");
        assert_ne!(
            Some(first),
            free(network, 29, 4, &taken),
            "by another number it is another one"
        );
        while let Some(own) = free(network, 29, 3, &taken) {
            assert!(!taken.contains(&own));
            taken.push(own);
        }
        // Six of eight: not the network's own, nor everybody's.
        taken.sort_unstable();
        let all = (1..=6).map(|host| Ipv4Addr::from(network + host));
        assert_eq!(taken, all.collect::<Vec<_>>());
        assert_eq!(free(network, 32, 3, &[]), None);
        assert_eq!(free(network, 31, 3, &[]), None);
    }
}
