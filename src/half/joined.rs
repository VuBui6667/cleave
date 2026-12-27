//! What a half does once it is over: the containers that live in the other
//! machine stay here by name, and a tunnel carries what is open between the
//! two. That lasts until the two part, because either of them has started
//! again or because somebody says so. Then the tunnel goes, stand-ins take the
//! names, and each machine is one like any other.

use std::fs;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use super::{Half, Known, TUNNELS, boot, carried, name, read as read_json, try_to};
use crate::container::{self, Container, docker, freeze, policies};
use crate::netlink::{self, Address, Neighbour, Netlink, TUNNEL_PORT};
use crate::protocol::{Decision, Phase};
use crate::relay::{self, Door, Task};
use crate::sockets::{self, Open};

/// Where it is written that all is over but the tunnel.
pub const MARK: &str = "joined";
/// How often the other machine is asked whether it has parted.
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize)]
pub struct Joined {
    /// Whether this is the copy, and where the other one is.
    copy: bool,
    other: Ipv4Addr,
    /// Its own address, and how often this machine had been carried on. In a
    /// copy of it, which somebody makes later, both are others. One that has
    /// hibernated keeps its address.
    own: Option<Ipv4Addr>,
    carried: Option<u64>,
    #[serde(skip)]
    asked: Option<Instant>,
    /// It has begun to part, and there is no way back.
    #[serde(skip)]
    parting: bool,
}

pub fn read(place: &Path) -> Result<Option<Joined>> {
    let path = place.join(MARK);
    path.exists().then(|| read_json(&path)).transpose()
}

/// Whether the machine has started again since it was joined: the tunnel is
/// gone, Docker has started the stand-ins, and nothing is left to do.
pub fn is_long_over(place: &Path) -> Result<bool> {
    let places: super::Places = read_json(&place.join("places"))?;
    Ok(place.join(MARK).exists() && places.boot != boot()?)
}

/// What the door is called that is to be at this port of the machine.
fn door_at(port: u16) -> String {
    format!("cleave-door-{port}")
}

/// A port for the door that no earlier one has.
pub fn free_door() -> Result<u16> {
    let all = ask_docker(&["ps", "-a", "--format", "{{.Names}}"])?;
    let is_free = |port: &u16| {
        !all.lines().any(|one| one == door_at(*port))
            && TcpListener::bind((Ipv4Addr::UNSPECIFIED, *port)).is_ok()
    };
    let mut all = TUNNEL_PORT..;
    all.find(is_free).context("no port is free for a door")
}

fn ask_docker(words: &[&str]) -> Result<String> {
    let output = Command::new("docker").args(words).output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "docker {}: {}",
        words[0],
        said.trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Fails unless Docker is there, and no longer on its way. Up to version 28 it
/// is no failure for `docker info` if nobody answers.
fn answers() -> Result<()> {
    let id = ask_docker(&["info", "-f", "{{.ID}}"])?;
    ensure!(!id.is_empty(), "Docker does not answer");
    Ok(())
}

impl Half {
    /// Whether this is the copy, and where the other half is.
    fn role(&self) -> (bool, Ipv4Addr) {
        match (&self.joined, &self.phase) {
            (Some(joined), _) => (joined.copy, joined.other),
            (None, Phase::Decided(Decision::Moved(to))) => (false, *to),
            _ => (true, self.facts.address),
        }
    }

    /// The containers that live in the other half, and their cgroups.
    fn behind(&self) -> (Vec<Container>, Vec<PathBuf>) {
        let (facts, places) = (&self.facts, &self.places);
        if self.role().0 {
            (
                [&facts.stay[..], &facts.asleep].concat(),
                [&places.staying[..], &places.sleeping].concat(),
            )
        } else {
            (facts.leave.clone(), places.leaving.clone())
        }
    }

    /// The other machine's door.
    fn door(&self) -> Door {
        Door {
            at: SocketAddrV4::new(self.role().1, self.places.door),
            word: self.facts.word.clone(),
        }
    }

    /// When it is over: what lives in the other half, a machine of this name,
    /// stays here asleep, with its cable pulled, so that Docker still knows its
    /// name and its address. Gives what could not be done about it.
    pub(super) fn keep(&mut self, other: &str) -> Result<String> {
        // What has been done is not done again: since then Docker may have
        // started some anew.
        let done = self.place.join("kept");
        if let Ok(kept) = fs::read_to_string(&done) {
            return Ok(kept);
        }
        let mut notes = vec!["kept".to_owned()];
        let (copy, there) = self.role();
        let (behind, groups) = self.behind();
        if copy {
            policies(&self.facts.leave, true)?;
            policies(&behind, false)?;
        }
        let restarted = self.restarted()?;
        if restarted {
            // Docker has started those that had a policy.
            docker(&["stop", "-t", "0"], &behind)?;
        }
        // Docker can pause only what runs. So they are stopped first, and run
        // no instruction in between.
        for group in &groups {
            container::stop_all(group)?;
        }
        let door = self.door();
        for one in &behind {
            let how = if copy { "stayed in" } else { "left for" };
            let text = format!(
                "{} is not here: with cleave it {how} the machine {other}, {there}, and runs there.",
                one.name
            );
            match one.leave_behind(&text, &door) {
                // Docker may start it as it always did: it starts the stand-in.
                Ok(true) => policies(std::slice::from_ref(one), true)?,
                Ok(false) => {}
                Err(error) => notes.push(format!("{error:#}")),
            }
        }
        if !restarted {
            freeze(&groups, false)?;
            let paused = docker(&["pause"], &behind);
            freeze(&groups, true)?;
            paused?;
        }
        if copy
            && !restarted
            && let Err(error) = self.open_way().context("the copy's own address")
        {
            notes.push(format!("{error:#}"));
        }
        if let Err(error) = self.make_door().context("the door for afterwards") {
            notes.push(format!("{error:#}"));
        }
        let notes = notes.join("\n");
        fs::write(done, &notes)?;
        Ok(notes)
    }

    /// The door by which the other machine's stand-ins come in when the two
    /// have parted. Until then its cable is pulled: that it answers is the sign
    /// that they have. Docker plugs it in when it starts it again.
    fn make_door(&mut self) -> Result<()> {
        let door = door_at(self.places.door);
        if ask_docker(&["inspect", &door]).is_err() {
            let task = Task::Door {
                word: self.facts.word.clone(),
            };
            let image = format!("cleave-door:{}", self.places.door);
            let files = self.place.join("door.tar");
            fs::write(&files, relay::image(&fs::read("/proc/self/exe")?, &task)?)?;
            let path = files.to_string_lossy().into_owned();
            let entry = "ENTRYPOINT [\"/cleave\"]";
            ask_docker(&["import", "--change", entry, &path, &image])?;
            fs::remove_file(files)?;
            // Were it to get the next address that is free, it would take it from
            // one that has a fixed one and starts later. Docker gives fixed ones
            // only where it was told the network's addresses.
            let copy = self.role().0;
            let own = self.places.given;
            let own = own.map(|[its, _, copys]| if copy { copys } else { its }.to_string());
            let port = format!("{}:{TUNNEL_PORT}", self.places.door);
            let mut words = vec!["run", "-d", "--name", &door, "--restart", "always"];
            words.extend(["--network", &self.facts.network, "-p", &port]);
            let fixed = own.iter().flat_map(|own| ["--ip", own]);
            let fixed: Vec<_> = words
                .iter()
                .copied()
                .chain(fixed)
                .chain([&*image])
                .collect();
            if ask_docker(&fixed).is_err() {
                let _ = ask_docker(&["rm", "-f", &door]);
                words.push(&image);
                ask_docker(&words)?;
            }
        }
        self.plug_door(false)
    }

    fn plug_door(&mut self, plugged: bool) -> Result<()> {
        let door = door_at(self.places.door);
        let process = ask_docker(&["inspect", "-f", "{{.State.Pid}}", &door])?;
        let process = process.parse()?;
        let its = netlink::inside(process, || Netlink::open()?.links())?;
        for cable in its.iter().filter_map(|link| link.peer) {
            self.here.set_cable(cable, plugged)?;
        }
        // Whoever asked while it was pulled has left word that nobody is there.
        let its = netlink::inside(process, || Netlink::open()?.addresses())?;
        let link = self.bridge()?;
        for address in its.iter().filter_map(|one| one.own) {
            let mac = [0; 6];
            let _ = self.here.forget(&Neighbour { link, address, mac });
        }
        Ok(())
    }

    /// Nothing is left to do but to watch over the tunnel.
    pub(super) fn join(&mut self) -> Result<()> {
        let (copy, other) = self.role();
        let joined = Joined {
            copy,
            other,
            own: self.own()?,
            carried: carried(),
            asked: None,
            parting: false,
        };
        let new = self.place.join("joined.new");
        fs::write(&new, serde_json::to_vec(&joined)?)?;
        fs::rename(new, self.place.join(MARK))?;
        self.joined = Some(joined);
        Ok(())
    }

    /// Orders from outside, while the two are joined.
    pub(super) fn obey_joined(&mut self, order: &str) -> Result<String> {
        let (order, _) = order.split_once(' ').unwrap_or((order, ""));
        match order {
            // From one who comes after a command that had come so far.
            "home" => Ok(self.stands()),
            "wake" | "keep" | "join" => Ok("joined".into()),
            "who" => {
                let (copy, other) = self.role();
                Ok(format!(
                    "{} {other}",
                    if copy { "copy" } else { "original" }
                ))
            }
            "open" => self.say_open(),
            "cut" => self.cut().map(|()| "cut".into()),
            "part" => self.part(),
            _ => bail!("not now: {order}"),
        }
    }

    /// Looks whether the two are to part, and parts them. Gives whether it is
    /// over here.
    pub(super) fn watch(&mut self) -> bool {
        let own = self.own().ok().flatten();
        let Some(joined) = &self.joined else {
            return false;
        };
        if joined.carried != carried() && own != joined.own {
            // Somebody has copied this machine: what it was joined to is not
            // the copy's, and its end of the tunnel is dead. If it was another
            // off, that one's half is not to be disturbed.
            let alone = super::another(&self.place).is_ok_and(|one| one.is_none());
            if own.is_none() || !alone {
                return false; // but soon
            }
            try_to("removing the tunnel", self.remove_tunnel());
            let _ = fs::remove_dir_all(&self.place);
            return true;
        }
        let (asked, parting) = (joined.asked, joined.parting);
        if !parting {
            try_to("the copy's own address", self.keep_way());
        }
        let parts = parting || self.started_anew() || {
            let due = asked.is_none_or(|asked| asked.elapsed() >= PAUSE);
            let open = due && relay::is_open(&self.door());
            if due && let Some(joined) = &mut self.joined {
                joined.asked = Some(Instant::now());
            }
            open
        };
        // Whoever is on its way in this machine counts on what is there.
        let alone = super::another(&self.place).is_ok_and(|one| one.is_none());
        if !parts || !alone {
            return false;
        }
        let parted = try_to("parting", self.part());
        if let Some(notes) = &parted {
            note!("{notes}");
        }
        parted.is_some()
    }

    /// Whether Docker has started one anew that lives in the other machine. The
    /// stand-in answers for its address now, and so does the tunnel.
    fn started_anew(&self) -> bool {
        let (behind, groups) = self.behind();
        let mut gone = behind.iter().filter(|one| !one.is_there());
        gone.any(|one| {
            let mut its = groups
                .iter()
                .filter(|group| group.to_string_lossy().contains(&one.id));
            its.any(|group| container::processes(group).is_ok_and(|all| !all.is_empty()))
        })
    }

    /// What is open through the tunnel: the connections that end when it goes.
    fn open_through(&mut self) -> Result<Vec<Open>> {
        let own = sockets::network(std::process::id()).context("no network")?;
        let addresses = |all: &[Container]| -> Vec<_> {
            all.iter().filter_map(|one| one.address).collect::<Vec<_>>()
        };
        let networks = |all: &[Container]| -> Vec<_> {
            networks(all).filter(|network| *network != own).collect()
        };
        let (behind, _) = self.behind();
        let (mut away, asleep) = (addresses(&behind), networks(&behind));
        if !self.role().0 {
            // Who came to the copy may have wanted one that lives here.
            away.extend(self.places.given.map(|given| given[1]));
            return Ok(sockets::open(|network, remote| {
                !asleep.contains(&network) && away.contains(&remote)
            }));
        }
        // In the copy everybody comes through the tunnel, also from outside,
        // but for who came to the copy itself. They stay (see `linger`).
        let mut here = addresses(&self.facts.leave);
        let its = self.here.addresses()?;
        here.extend(its.into_iter().filter_map(|one| one.own));
        let live = networks(&self.facts.leave);
        Ok(sockets::open(|network, remote| {
            !remote.is_loopback()
                && !here.contains(&remote)
                && !asleep.contains(&network)
                && (live.contains(&network) || away.contains(&remote))
        }))
    }

    /// How many connections are open through the tunnel, and with whom.
    fn say_open(&mut self) -> Result<String> {
        let (behind, _) = self.behind();
        let mut all: Vec<(String, u32)> = vec![];
        for one in self.open_through()? {
            let who = behind
                .iter()
                .find(|who| who.address == Some(*one.flow.peer.ip()));
            let copys = self.places.given.map(|given| given[1]);
            let who = match who {
                Some(who) => who.name.clone(),
                None if copys == Some(*one.flow.peer.ip()) => {
                    format!("who came to {}", self.role().1)
                }
                None => one.flow.peer.ip().to_string(),
            };
            match all.iter_mut().find(|(known, _)| *known == who) {
                Some((_, many)) => *many += 1,
                None => all.push((who, 1)),
            }
        }
        let all = all.iter().map(|(who, many)| format!("{who} ({many})"));
        Ok(all.collect::<Vec<_>>().join(", "))
    }

    /// What is open through the tunnel ends, and as long as there is one both
    /// ends hear of it. Else a server would keep the session, and its locks,
    /// for hours.
    fn cut(&mut self) -> Result<()> {
        let open = self.open_through()?;
        for one in &open {
            let _ = one.end(); // it may have ended by itself
        }
        if !open.is_empty() {
            thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    }

    /// The two part, and this machine is one like any other. Every step may
    /// have been done before. Gives what could not be done.
    fn part(&mut self) -> Result<String> {
        if let Some(joined) = &mut self.joined {
            joined.parting = true;
        }
        let (copy, _) = self.role();
        self.cut()?;
        self.remove_tunnel()?;
        answers()?;
        if copy {
            self.have_own_network().context("the copy's own network")?;
        }
        let (behind, _) = self.behind();
        // Whom they knew beyond the tunnel has another hardware address now.
        self.know_anew()?;
        // The stand-ins take their places. Whom nobody can need only ends, and
        // so does whoever has none: Docker would start what lives elsewhere.
        let there = behind.into_iter().filter(Container::is_there);
        let (serve, end): (Vec<_>, Vec<_>) = there.partition(Container::is_stood_in_for);
        let mut notes = vec!["parted".to_owned()];
        for done in [
            self.plug_door(true).context("the door"),
            docker(&["restart", "-t", "0"], &serve),
            docker(&["kill"], &end),
        ] {
            notes.extend(done.err().map(|error| format!("{error:#}")));
        }
        fs::remove_dir_all(&self.place)?;
        Ok(notes.join("\n"))
    }

    /// The connections in the copy of whoever came to it by its own address,
    /// and not by the original's: no tunnel is between the two.
    fn came_here(&self) -> Vec<Open> {
        let own = self.places.given.map(|given| given[1]);
        let live: Vec<_> = networks(&self.facts.leave).collect();
        sockets::open(|network, remote| live.contains(&network) && Some(remote) == own)
    }

    /// After parting. Whoever came to the copy itself goes on as before: they
    /// come from the address that it had on the network until then, and until
    /// the last of them is gone it is answered for.
    pub(super) fn linger(&mut self) {
        let Some([_, own, _]) = self.places.given.filter(|_| self.role().0) else {
            return;
        };
        let its = |one: &Address| one.own == Some(own) && one.bits == 32;
        while self.here.addresses().is_ok_and(|all| all.iter().any(its))
            && !self.came_here().is_empty()
        {
            thread::sleep(PAUSE);
        }
        let gone = self.here.remove_addresses(its);
        try_to(
            "the address that nobody comes from any more",
            gone.map_err(Into::into),
        );
    }

    fn remove_tunnel(&mut self) -> Result<()> {
        let tunnel = name(self.facts.tunnel);
        let links = self.here.links()?;
        let Some(tunnel) = links.iter().find(|link| link.name == tunnel) else {
            return Ok(());
        };
        self.here.remove_link(tunnel.index)?;
        // Everything fits onto the bridge again, unless another off has a
        // tunnel there.
        let mut others = links.iter().filter(|link| link.index != tunnel.index);
        if let Some(bridge) = tunnel.master
            && !others.any(|link| link.master == Some(bridge) && link.name.starts_with(TUNNELS))
        {
            self.here.set_mtu(bridge, self.places.mtu)?;
        }
        Ok(())
    }

    /// In the copy: Docker leads who comes to a published port to the container,
    /// but the way there is the network's old one, and it goes to the original.
    /// With an address of the copy's own on the bridge there is a way.
    fn open_way(&mut self) -> Result<()> {
        let own = self.places.network.zip(self.places.given);
        let Some(((gateway, bits), [_, own, _])) = own else {
            return Ok(()); // there has been none before
        };
        let bridge = self.bridge()?;
        self.here.add_address(bridge, own, bits)?;
        come_from(
            own,
            &self.places.bridge,
            network_of(gateway, bits),
            bits,
            true,
        )
    }

    /// In the copy: a Docker that starts again while its containers run on has
    /// given the bridge its address back. As long as the two are joined that is
    /// the original's. Not before it answers, though: while it starts it looks
    /// whether the address is there, and gives the network up if it is not.
    /// Until then nobody is told that it is here.
    fn keep_way(&mut self) -> Result<()> {
        let gateway = self.places.network.map(|(gateway, _)| gateway);
        let mut all = self.here.addresses()?.into_iter();
        let back = self.role().0 && all.any(|one| one.own.is_some() && one.own == gateway);
        if !back {
            return Ok(());
        }
        if answers().is_err() {
            return self.says_where_it_is(false);
        }
        self.here.remove_addresses(|one| one.own == gateway)?;
        self.says_where_it_is(true)?;
        self.know_anew()?; // all have heard of it when this machine asked for one of them
        for (filter, _) in &self.places.filtered {
            fs::write(filter, "0")?;
        }
        self.open_way()
    }

    /// In the copy: the network's gateway is this machine again, as it was in
    /// the original, and no longer the original.
    fn have_own_network(&mut self) -> Result<()> {
        let Some(((gateway, bits), [_, own, _])) = self.places.network.zip(self.places.given)
        else {
            return Ok(());
        };
        let bridge = self.bridge()?;
        self.here
            .remove_addresses(|one| one.link == bridge && one.own.is_some())?;
        self.here.add_address(bridge, gateway, bits)?;
        self.says_where_it_is(true)?;
        if !self.came_here().is_empty() {
            self.here.add_address(bridge, own, 32)?; // it is not the network's
        }
        come_from(
            own,
            &self.places.bridge,
            network_of(gateway, bits),
            bits,
            false,
        )?;
        for (filter, was) in &self.places.filtered {
            fs::write(filter, was)?;
        }
        Ok(())
    }

    /// Whether the bridge answers who asks for one of its addresses.
    fn says_where_it_is(&self, yes: bool) -> Result<()> {
        let of = |one: &str| format!("/proc/sys/net/ipv4/conf/{one}/arp_ignore");
        let how = if yes {
            fs::read_to_string(of("default"))?
        } else {
            "8".to_owned()
        };
        Ok(fs::write(of(&self.places.bridge), how.trim())?)
    }

    /// Those that live here ask anew where the others are.
    fn know_anew(&self) -> Result<()> {
        let here = if self.role().0 {
            &self.facts.leave
        } else {
            &self.facts.stay
        };
        for one in here.iter().filter(|one| one.is_there()) {
            let network = netlink::inside(one.process, Netlink::open)?;
            Known::new(network, None).forget()?;
        }
        Ok(())
    }

    fn bridge(&mut self) -> Result<u32> {
        let links = self.here.links()?;
        let bridge = links.iter().find(|link| link.name == self.places.bridge);
        Ok(bridge.context("the machine has no bridge")?.index)
    }
}

pub(super) fn network_of(gateway: Ipv4Addr, bits: u8) -> u32 {
    u32::from(gateway) & u32::MAX.checked_shl(u32::from(32 - bits)).unwrap_or(0)
}

/// The networks in which these containers run.
fn networks(all: &[Container]) -> impl Iterator<Item = u64> {
    let there = all.iter().filter(|one| one.is_there());
    there.filter_map(|one| sockets::network(one.process))
}

/// Whoever comes to these containers from outside of their network comes from
/// this machine's own address there: so the answer finds its way back, and does
/// not go to the original, which knows nothing of it. Or no longer does. It is
/// not a masquerade: that one would forget them all when the address goes.
fn come_from(own: Ipv4Addr, bridge: &str, network: u32, bits: u8, on: bool) -> Result<()> {
    let run = |program: &str, words: &str| -> Result<()> {
        let output = Command::new(program).args(words.split(' ')).output();
        let output = output.with_context(|| program.to_owned())?;
        let said = String::from_utf8_lossy(&output.stderr);
        ensure!(output.status.success(), "{program}: {}", said.trim());
        Ok(())
    };
    let network = format!("{}/{bits}", Ipv4Addr::from(network));
    let rule = format!("POSTROUTING -o {bridge} ! -s {network} -j SNAT --to-source {own}");
    let is_there = || run("iptables", &format!("-w -t nat -C {rule}"));
    if !on {
        while is_there().is_ok() {
            run("iptables", &format!("-w -t nat -D {rule}"))?;
        }
        let _ = run("nft", "delete table ip cleave"); // there may be none
        return Ok(());
    }
    let nft = format!(
        "add table ip cleave; add chain ip cleave out {{ type nat hook postrouting priority 90; }}; \
         add rule ip cleave out oifname {bridge} ip saddr != {network} snat to {own}"
    );
    is_there()
        .or_else(|_| run("iptables", &format!("-w -t nat -I {rule}")))
        .or_else(|error| run("nft", &nft).with_context(|| format!("{error:#}")))
}
