//! A PostgreSQL backend, seen from inside its machine. `lift` brings this
//! program there, so that nothing but PostgreSQL has to be installed.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::{Args, Subcommand};
use object::{Object, ObjectKind, ObjectSection, ObjectSymbol, ReadCache};
use serde::{Deserialize, Serialize};

use crate::netlink::Netlink;
use crate::valve::Flow;

const TICK: Duration = Duration::from_millis(2);
/// With which of its addresses the machine asks others who they are.
const ARP_ANNOUNCE: &str = "/proc/sys/net/ipv4/conf/all/arp_announce";
/// What every transaction of PostgreSQL begins with, and nothing else calls.
const BEGIN: &str = "AtStart_GUC";
/// Two instructions of x86-64. How far it is follows, from behind them.
const CALL: u8 = 0xe8;
const JUMP: u8 = 0xe9;

/// How long a session may take to end when it is told to.
const TO_END: Duration = Duration::from_secs(5);
/// Said where nothing at all might be a word that was lost.
pub const NONE: &str = "none";
/// What an exported snapshot says once it is of no use any more.
const GONE: &str = "gone\n";
/// PostgreSQL's REPEATABLE READ, and above it there is only SERIALIZABLE.
const REPEATABLE_READ: i32 = 2;

#[derive(Subcommand)]
pub enum Errand {
    /// Whether they may leave, all of them together
    Look {
        #[command(flatten)]
        of: Sessions,
    },
    /// The machine's address a second time, where a copy keeps it
    Keep {
        address: Ipv4Addr,
        /// Where the program of this lift is
        place: PathBuf,
    },
    /// That address no more, unless another lift needs it
    Release { address: Ipv4Addr, place: PathBuf },
    /// While nobody hears them: they are in the same transactions as before,
    /// and nobody else has come to rely on them
    Still {
        #[command(flatten)]
        of: Sessions,
    },
    /// In the copy, once it has this address: they are there and may leave,
    /// each ends with its transaction, and nobody else is in their way
    Receive {
        #[command(flatten)]
        of: Sessions,
        #[arg(long)]
        address: Ipv4Addr,
        /// In seconds
        #[arg(long)]
        patience: u64,
    },
    /// Which of the connections the machine still has, or that it has none
    Has { flows: Vec<Flow> },
    /// In the copy: all others are told to end
    Alone {
        #[command(flatten)]
        of: Sessions,
    },
    /// They end here: whether they have, and who else had to
    End {
        #[command(flatten)]
        of: Sessions,
    },
}

/// A session, as PostgreSQL knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub pid: u32,
    /// Its virtual transaction.
    pub transaction: String,
    pub flow: Flow,
}

impl FromStr for Session {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let words: Vec<&str> = text.split(',').collect();
        let [pid, transaction, flow] = words[..] else {
            bail!("a session is its process, its transaction and its connection");
        };
        Ok(Self {
            pid: pid.parse()?,
            transaction: transaction.to_owned(),
            flow: flow.parse()?,
        })
    }
}

impl fmt::Display for Session {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{},{},{}", self.pid, self.transaction, self.flow)
    }
}

/// Sessions of one server that leave together.
#[derive(Args)]
pub struct Sessions {
    /// Who asks PostgreSQL
    #[arg(long)]
    user: String,
    /// The server's data directory
    #[arg(long)]
    data: PathBuf,
    #[arg(required = true)]
    all: Vec<Session>,
}

/// Who has exported a snapshot, its file, and the oldest transaction in it.
type Exported<'a> = (&'a Session, PathBuf, String);

/// How to say something about one of them, and nothing more if it is the only
/// one.
pub fn about(pid: u32, all: usize) -> String {
    match all {
        1 => String::new(),
        _ => format!("backend {pid}: "),
    }
}

fn list(pids: impl IntoIterator<Item = u32>) -> String {
    let pids: Vec<String> = pids.into_iter().map(|pid| pid.to_string()).collect();
    pids.join(",")
}

/// Which sessions.
pub enum Which<'a> {
    /// All that have this `application_name`.
    Named(&'a str),
    Backends(&'a [u32]),
}

impl Which<'_> {
    /// What PostgreSQL has to be asked about them.
    pub fn question(&self) -> String {
        let that = match self {
            Self::Named(name) => format!("s.application_name = '{}'", name.replace('\'', "''")),
            Self::Backends(pids) => format!("s.pid in ({})", list(pids.iter().copied())),
        };
        format!(
            "select s.pid, coalesce(host(s.client_addr), 'a local socket'), \
             coalesce(s.client_port, -1), current_setting('port'), \
             s.xact_start is not null, s.backend_xid is null, \
             (select count(*) from pg_locks l where l.pid = s.pid and l.mode <> 'AccessShareLock' \
              and not (l.locktype = 'virtualxid' and l.mode = 'ExclusiveLock')), \
             (select l.virtualtransaction from pg_locks l where l.pid = s.pid \
              and l.virtualxid = l.virtualtransaction), \
             current_setting('data_directory') \
             from pg_stat_activity s where s.backend_type = 'client backend' \
             and s.pid <> pg_backend_pid() and {that} order by s.backend_start, s.pid"
        )
    }

    /// The server's data directory and the sessions, unless what PostgreSQL
    /// has answered is against their leaving.
    pub fn answer(&self, found: &str, address: Ipv4Addr) -> Result<(String, Vec<Session>)> {
        let rows: Vec<&str> = found.lines().collect();
        ensure!(!rows.is_empty(), "no such session");
        let pids = match self {
            Self::Named(_) => &[][..],
            Self::Backends(pids) => pids,
        };
        for pid in pids {
            let row = format!("{pid}|");
            ensure!(
                rows.iter().any(|one| one.starts_with(&row)),
                "{}no such session",
                about(*pid, pids.len())
            );
        }
        let mut data = String::new();
        let mut all = vec![];
        for row in &rows {
            let row: Vec<&str> = row.splitn(9, '|').collect();
            let [
                pid,
                peer,
                peer_port,
                port,
                begun,
                no_id,
                locks,
                transaction,
                directory,
            ] = row[..]
            else {
                bail!("PostgreSQL answered {found:?}");
            };
            let pid = pid.parse()?;
            let who = about(pid, rows.len());
            let peer: Ipv4Addr = peer
                .parse()
                .with_context(|| format!("{who}the session comes from {peer}, not over IPv4"))?;
            ensure!(begun == "t", "{who}the session is in no transaction");
            ensure!(
                no_id == "t",
                "{who}the session has written: it has a transaction id"
            );
            ensure!(
                locks == "0",
                "{who}the session holds locks above ACCESS SHARE, {locks} of them"
            );
            directory.clone_into(&mut data);
            all.push(Session {
                pid,
                transaction: transaction.to_owned(),
                flow: Flow {
                    machine: SocketAddrV4::new(address, port.parse()?),
                    peer: SocketAddrV4::new(peer, peer_port.parse()?),
                },
            });
        }
        Ok((data, all))
    }
}

pub fn run(errand: &Errand) -> Result<String> {
    match errand {
        Errand::Look { of } => {
            for one in &of.all {
                // One that ends while it is looked at has nothing to show.
                one.look(&of.data).map_err(|error| {
                    let who = about(one.pid, of.all.len());
                    if one.is_there() {
                        anyhow!("{who}{error:#}")
                    } else {
                        anyhow!("{who}the session has ended")
                    }
                })?;
            }
            let exported = of.exported()?;
            let [relies] = of.ask([&of.who_relies(&exported)])?;
            of.leave_nobody_behind(&exported, &relies)?;
            Ok(String::new())
        }
        Errand::Keep { address, place } => {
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
            here.add_address(index, *address, 32)?;
            // Nobody but the card's own address asks the others who they are.
            fs::write(ARP_ANNOUNCE, "2")?;
            Ok(String::new())
        }
        Errand::Release { address, place } => {
            let all = place.parent().context("no place")?;
            let turn = File::open(all)?;
            turn.lock()?;
            match fs::remove_file(place.join("keeps")) {
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
                done => done?,
            }
            let mut others = fs::read_dir(all)?.flatten();
            if !others.any(|other| other.path().join("keeps").exists()) {
                let mut here = Netlink::open()?;
                let index = loopback(&mut here)?;
                here.remove_addresses(|one| one.link == index && one.own == Some(*address))?;
                let before = all.join("arp_announce");
                fs::write(ARP_ANNOUNCE, fs::read(&before)?)?;
                fs::remove_file(before)?;
            }
            Ok(String::new())
        }
        Errand::Still { of } => {
            let pids: Vec<u32> = of.all.iter().map(|one| one.pid).collect();
            let which = Which::Backends(&pids);
            let exported = of.exported()?;
            let [found, relies] = of.ask([&which.question(), &of.who_relies(&exported)])?;
            of.are_still(&which, &found)?;
            of.leave_nobody_behind(&exported, &relies)?;
            Ok(String::new())
        }
        Errand::Receive {
            of,
            address,
            patience,
        } => {
            let end = Instant::now() + Duration::from_secs(*patience);
            of.receive(*address, end)?;
            Ok(String::new())
        }
        Errand::Alone { of } => {
            of.ask([&of.end_others()])?;
            Ok(String::new())
        }
        Errand::Has { flows } => {
            let all = connections("self")?;
            let has = |flow: &&Flow| {
                all.iter()
                    .any(|one| one.flow == Some(**flow) && !one.is_over)
            };
            let has: Vec<String> = flows.iter().filter(has).map(Flow::to_string).collect();
            Ok(match &has[..] {
                [] => NONE.to_owned(),
                _ => has.join(" "),
            })
        }
        Errand::End { of } => {
            let mut late = vec![];
            let ended = of.end(&mut late)?;
            Ok([vec![ended.to_string()], late].concat().join(" "))
        }
    }
}

fn loopback(here: &mut Netlink) -> Result<u32> {
    let links = here.links()?;
    let loopback = links.iter().find(|link| link.name == "lo");
    Ok(loopback.context("the machine has no loopback")?.index)
}

/// Whether the client is beyond the card that has the connection's address.
/// What goes another way is not seen outside, where a connection is handed over.
fn is_outside(flow: Flow) -> Result<bool> {
    let mut here = Netlink::open()?;
    let loopback = loopback(&mut here)?; // which may have that address too
    let way = here.way(*flow.peer.ip())?;
    let own = here.addresses()?.into_iter();
    let mut own = own.filter(|one| one.own == Some(*flow.machine.ip()) && one.link != loopback);
    Ok(own.any(|one| Some(one.link) == way))
}

impl Sessions {
    /// Asks PostgreSQL, from beside it, and gives an answer for each statement.
    fn ask<const N: usize>(&self, statements: [&str; N]) -> Result<[String; N]> {
        let mut psql = Command::new("psql");
        psql.args([
            "-U",
            &self.user,
            "-d",
            "postgres",
            "-XAtq",
            "-v",
            "ON_ERROR_STOP=1",
        ]);
        for statement in statements {
            psql.args(["-c", statement, "-c", "\\echo --"]);
        }
        let done = psql.stdin(Stdio::null()).output();
        let done = done.context("psql does not start")?;
        let wrong = String::from_utf8_lossy(&done.stderr);
        ensure!(done.status.success(), "{}", wrong.trim());
        let mut answers = [const { String::new() }; N];
        let mut lines = str::from_utf8(&done.stdout)?.lines();
        for answer in &mut answers {
            for line in lines.by_ref().take_while(|line| *line != "--") {
                answer.push_str(line);
                answer.push('\n');
            }
        }
        Ok(answers)
    }

    fn pids(&self) -> String {
        list(self.all.iter().map(|one| one.pid))
    }

    /// What they have not done in their transactions by now, they had not done
    /// at any time before either.
    fn are_still(&self, which: &Which, found: &str) -> Result<()> {
        let address = *self.all[0].flow.machine.ip();
        let (_, now) = which.answer(found, address)?;
        for one in &self.all {
            let is_so = |now: &Session| now.pid == one.pid && now.transaction == one.transaction;
            ensure!(
                now.iter().any(is_so),
                "{}it is in another transaction",
                about(one.pid, self.all.len())
            );
        }
        Ok(())
    }

    /// The snapshots that they have exported, and for each its file.
    fn exported(&self) -> Result<Vec<Exported<'_>>> {
        let mut all = vec![];
        for file in fs::read_dir(self.data.join("pg_snapshots"))? {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            for one in &self.all {
                let (backend, transaction) =
                    one.transaction.split_once('/').context("no transaction")?;
                let (backend, transaction): (u32, u32) = (backend.parse()?, transaction.parse()?);
                if name.starts_with(&format!("{backend:08X}-{transaction:08X}-"))
                    && let Ok(text) = fs::read_to_string(file.path())
                {
                    if text == GONE {
                        continue;
                    }
                    let oldest = text.lines().find_map(|line| line.strip_prefix("xmin:"));
                    let oldest = oldest.context("a snapshot of another kind")?.to_owned();
                    all.push((one, file.path(), oldest));
                }
            }
        }
        Ok(all)
    }

    fn has(&self, pid: u32) -> bool {
        self.all.iter().any(|one| one.pid == pid)
    }

    /// What PostgreSQL has to be asked about who may rely on the locks of one of
    /// them.
    ///
    /// The first session of a `pg_dump -j` holds them for all others, which
    /// read by its snapshot. PostgreSQL does not say so of anybody. But whoever
    /// reads by a snapshot has its oldest transaction as his own until he ends,
    /// and reads all that he reads at one moment. And where the first one has
    /// its snapshot from somebody else, by `--snapshot`, the others come for
    /// the same application and from the same place.
    fn who_relies(&self, exported: &[Exported]) -> String {
        let by: Vec<String> = exported
            .iter()
            .map(|(one, _, oldest)| format!(", ({}, '{oldest}')", one.pid))
            .collect();
        format!(
            "select other.pid, one.pid \
             from pg_stat_activity one join pg_stat_activity other using (datid) \
             where one.pid in ({pids}) and other.pid not in (one.pid, pg_backend_pid()) \
             and other.backend_type = 'client backend' \
             and ((one.pid, other.backend_xmin::text) in (values (0, ''){by}) \
              or other.pid not in ({pids}) and other.backend_xmin = one.backend_xmin \
              and other.application_name = one.application_name \
              and other.client_addr = one.client_addr) order by other.pid",
            pids = self.pids(),
            by = by.concat()
        )
    }

    /// Who may rely on the locks of one of them, and on whose.
    fn rely_on_them(exported: &[Exported], found: &str) -> Result<Vec<(u32, u32)>> {
        let mut known = HashMap::new();
        let mut at_one_moment = |pid: u32| -> Result<bool> {
            if let Some(so) = known.get(&pid) {
                return Ok(*so);
            }
            let level = Memory::of(pid).and_then(|memory| memory.read("XactIsoLevel"));
            let so = match level {
                Ok(level) => i32::from_ne_bytes(level) >= REPEATABLE_READ,
                Err(_) if !is_there(pid) => false,
                Err(error) => return Err(error),
            };
            known.insert(pid, so);
            Ok(so)
        };
        let mut all = vec![];
        for pair in found.lines() {
            let (who, whom) = pair.split_once('|').context("not a pair")?;
            let (who, whom) = (who.parse()?, whom.parse()?);
            let has_exported = exported.iter().any(|(one, ..)| one.pid == whom);
            if at_one_moment(who)? && (has_exported || at_one_moment(whom)?) {
                all.push((who, whom));
            }
        }
        Ok(all)
    }

    /// Whoever relies on the locks of one of them leaves with it.
    fn leave_nobody_behind(&self, exported: &[Exported], found: &str) -> Result<()> {
        let all = Self::rely_on_them(exported, found)?;
        let mut behind: Vec<u32> = all.iter().map(|(who, _)| *who).collect();
        behind.retain(|pid| !self.has(*pid));
        behind.dedup();
        if let Some((_, whom)) = all.iter().find(|(who, _)| !self.has(*who)) {
            let behind = list(behind);
            bail!(
                "{behind} read at the same moment as backend {whom}, as the sessions of a \
                 `pg_dump -j` do, and may rely on its locks: they can only leave together, with \
                 --pid {},{behind}",
                self.pids()
            );
        }
        for (one, ..) in exported {
            ensure!(
                all.iter().any(|(_, whom)| *whom == one.pid),
                "backend {} has exported its snapshot, and nobody reads by it yet: whoever will, \
                 as the rest of a `pg_dump -j` that has just begun, relies on its locks",
                one.pid
            );
        }
        Ok(())
    }

    /// In the copy nobody but them has anything to do: the others are told to
    /// end. Gives those that hold a lock which is in everybody's way, or wait
    /// for one.
    fn end_others(&self) -> String {
        format!(
            "select pid from (select pid, pg_terminate_backend(pid), exists (select from pg_locks l \
             where l.pid = s.pid and l.mode = 'AccessExclusiveLock') as is_in_the_way \
             from pg_stat_activity s where backend_type = 'client backend' \
             and pid not in (pg_backend_pid(), {}) offset 0) as others where is_in_the_way",
            self.pids()
        )
    }

    fn receive(&self, address: Ipv4Addr, end: Instant) -> Result<()> {
        // A `pg_dump -j` asks for a lock again before each table, and does not
        // wait for it: who waits for one there would be in its way. One session
        // alone can wait, until all others have ended.
        let others = match self.all.len() {
            1 => String::new(),
            _ => self.ask([&self.end_others()])?.concat(),
        };
        let mut here = Netlink::open()?;
        let mut has = |address| -> Result<bool> {
            let all = here.addresses()?;
            Ok(all.iter().any(|one| one.own == Some(address)))
        };
        until(end, "the copy does not get its address", || has(address))?;
        for one in &self.all {
            let who = about(one.pid, self.all.len());
            ensure!(one.is_there(), "{who}the session had ended by itself");
            ensure!(
                has(*one.flow.machine.ip())? && connection(one.pid)? == one.flow,
                "{who}the connection is not in the copy"
            );
            // First no other transaction can begin, and then this one is looked
            // at.
            let memory = Memory::of(one.pid)?;
            memory.make_it_the_last()?;
            one.may_leave(&memory, &self.data)
                .with_context(|| format!("{who}the session has changed meanwhile"))?;
        }
        for other in others.lines() {
            let other = other.parse()?;
            until(end, "somebody else holds a lock in the copy", || {
                Ok(!is_there(other))
            })?;
        }
        // The way to the client may take smaller packets than the card, and
        // whoever says so says it to the original.
        fs::write("/proc/sys/net/ipv4/tcp_mtu_probing", "1")?;
        Ok(())
    }

    /// May be done twice. Gives whether it is done; `late` are others that had
    /// to end too.
    fn end(&self, late: &mut Vec<String>) -> Result<bool> {
        let end = Instant::now() + TO_END;
        // Somebody may have come just now who relies on locks that are about to
        // go. By a snapshot of theirs nobody can read from here on, as its file
        // says something else; and who does ends first. The file itself
        // PostgreSQL removes.
        let exported = self.exported()?;
        let mut taken = vec![];
        for (_, file, _) in &exported {
            if file.extension().is_none() {
                let mut aside = file.clone().into_os_string();
                aside.push(".cleave");
                fs::rename(file, &aside)?;
                fs::write(file, GONE)?;
                taken.push(PathBuf::from(aside));
            } else {
                taken.push(file.clone());
            }
        }
        let [relies] = self.ask([&self.who_relies(&exported)])?;
        let others = Self::rely_on_them(&exported, &relies)?;
        let others = others.into_iter().map(|(who, _)| who);
        let mut others: Vec<u32> = others.filter(|pid| !self.has(*pid)).collect();
        others.dedup();
        for other in others {
            tell_to_end(other);
            if until(end, "", || Ok(!is_there(other))).is_err() {
                return Ok(false);
            }
            late.push(other.to_string());
        }
        for file in taken {
            fs::remove_file(file)?;
        }
        let is_over = |one: &Session| connection(one.pid).ok() != Some(one.flow);
        for one in self.all.iter().filter(|one| !is_over(one)) {
            tell_to_end(one.pid);
        }
        // Whoever has closed his connection has let go of his locks before.
        Ok(until(end, "", || Ok(self.all.iter().all(is_over))).is_ok())
    }
}

/// As PostgreSQL's `pg_terminate_backend` does.
fn tell_to_end(pid: u32) {
    // SAFETY: kill has no conditions.
    unsafe { libc::kill(pid.cast_signed(), libc::SIGTERM) };
}

/// One that has ended, and whose parent has not noticed, has no program.
fn is_there(pid: u32) -> bool {
    fs::read_link(format!("/proc/{pid}/exe")).is_ok()
}

fn until(end: Instant, or: &str, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    while !done()? {
        ensure!(Instant::now() < end, "{or}");
        thread::sleep(TICK);
    }
    Ok(())
}

impl Session {
    fn is_there(&self) -> bool {
        is_there(self.pid)
    }

    /// Whether it may leave, and has the connection that PostgreSQL says.
    fn look(&self, data: &Path) -> Result<()> {
        let memory = Memory::of(self.pid)?;
        self.may_leave(&memory, data)?;
        memory.can_end()?;
        let flow = connection(self.pid)?;
        ensure!(
            is_outside(flow)?,
            "the session comes from inside the machine, or by another way than its card"
        );
        ensure!(
            flow == self.flow,
            "PostgreSQL and the kernel do not agree on the session's connection: {} and {flow}",
            self.flow
        );
        Ok(())
    }

    /// It only reads, and will go on doing so.
    fn may_leave(&self, memory: &Memory, data: &Path) -> Result<()> {
        ensure!(
            memory.is("XactReadOnly")?,
            "the session's transaction is not READ ONLY"
        );
        // Within a savepoint it may be so for the moment only.
        ensure!(
            memory.read::<8>("CurTransactionResourceOwner")?
                == memory.read("TopTransactionResourceOwner")?,
            "the session is within a savepoint"
        );
        // Until then it may still say READ WRITE, and it would see another
        // moment than it does here.
        ensure!(
            memory.is("FirstSnapshotSet")?,
            "the session's transaction has not read anything yet"
        );
        if let Some(file) = self.writes(data)? {
            bail!("the session writes {}", file.display());
        }
        ensure!(!self.has_children()?, "the session has started a program");
        Ok(())
    }

    /// Not every kernel has a list of them.
    fn has_children(&self) -> Result<bool> {
        for process in fs::read_dir("/proc")?.flatten() {
            let Ok(is) = fs::read_to_string(process.path().join("stat")) else {
                continue; // not one, or gone
            };
            // Behind its name, in which there may be anything: how it is, and
            // whose child.
            let behind = is.rsplit(')').next().unwrap_or_default();
            if behind.split_whitespace().nth(1) == Some(&self.pid.to_string()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// A file outside of PostgreSQL's own that it writes: the rest of it would
    /// come into the copy's.
    fn writes(&self, data: &Path) -> Result<Option<PathBuf>> {
        let spaces = fs::read_dir(data.join("pg_tblspc"));
        let spaces = spaces.into_iter().flatten().flatten();
        let own: Vec<PathBuf> = [data.to_owned(), data.join("pg_wal")]
            .into_iter()
            .chain(spaces.map(|space| space.path()))
            .filter_map(|path| path.canonicalize().ok())
            .collect();
        for file in fs::read_dir(format!("/proc/{}/fd", self.pid))?.flatten() {
            let number = file.file_name().to_string_lossy().into_owned();
            let path = file.path();
            let (Ok(is), Ok(file)) = (path.metadata(), fs::read_link(&path)) else {
                continue; // closed meanwhile
            };
            // The first three are the server's, and may be its log.
            if number.parse::<u32>()? > 2
                && is.is_file()
                && !own.iter().any(|own| file.starts_with(own))
                && is_written(&format!("/proc/{}/fdinfo/{number}", self.pid))
            {
                return Ok(Some(file));
            }
        }
        Ok(None)
    }
}

/// Whether an open file is open for writing.
pub fn is_written(info: &str) -> bool {
    let info = fs::read_to_string(info).unwrap_or_default();
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    let flags = flags.and_then(|flags| i32::from_str_radix(flags.trim(), 8).ok());
    flags.is_some_and(|flags| flags & libc::O_ACCMODE != libc::O_RDONLY)
}

/// A PostgreSQL program, of which only what is asked for is read.
type Program<'a> = object::File<'a, &'a ReadCache<File>>;

/// What a backend keeps in variables that no view shows. Its program names
/// them, for its extensions.
struct Memory {
    process: u32,
    memory: File,
    places: Vec<(&'static str, u64)>,
}

impl Memory {
    const NAMES: [&str; 10] = [
        "XactReadOnly",
        "XactIsoLevel",
        "FirstSnapshotSet",
        "CurTransactionResourceOwner",
        "TopTransactionResourceOwner",
        "IdleSessionTimeout", // since 14
        "ProcDiePending",
        "InterruptPending",
        "ProcessInterrupts",
        BEGIN,
    ];

    fn of(process: u32) -> Result<Self> {
        let path = format!("/proc/{process}/exe");
        let program = ReadCache::new(File::open(&path)?);
        let program = Program::parse(&program).context("reading PostgreSQL's program")?;
        let base = if program.kind() == ObjectKind::Dynamic {
            let name = fs::read_link(&path)?.to_string_lossy().into_owned();
            let maps = fs::read_to_string(format!("/proc/{process}/maps"))?;
            let first = maps.lines().find(|line| line.ends_with(&name));
            let start = first.and_then(|line| line.split('-').next());
            u64::from_str_radix(start.context("PostgreSQL's program is not mapped")?, 16)?
        } else {
            0
        };
        let named = program
            .dynamic_symbols()
            .filter(ObjectSymbol::is_definition);
        let places: Vec<_> = named
            .filter_map(|symbol| {
                let name = Self::NAMES.iter().find(|name| symbol.name() == Ok(name))?;
                Some((*name, base + symbol.address()))
            })
            .collect();
        for name in Self::NAMES {
            ensure!(
                places.iter().any(|(known, _)| *known == name),
                "this PostgreSQL has no {name}: it has to be version 14 or later"
            );
        }
        Ok(Self {
            process,
            memory: File::open(format!("/proc/{process}/mem"))?,
            places,
        })
    }

    fn place(&self, name: &str) -> u64 {
        let place = self.places.iter().find(|(known, _)| *known == name);
        place.expect("one of the names").1
    }

    fn read<const SIZE: usize>(&self, name: &str) -> Result<[u8; SIZE]> {
        let mut bytes = [0; SIZE];
        self.memory.read_exact_at(&mut bytes, self.place(name))?;
        Ok(bytes)
    }

    fn is(&self, name: &str) -> Result<bool> {
        Ok(self.read(name)? == [1])
    }

    /// Whether a transaction of this program can be made its last one: a
    /// compiler may have put what they begin with into its caller.
    fn can_end(&self) -> Result<()> {
        ensure!(
            cfg!(target_arch = "x86_64"),
            "a session can only leave a machine that is x86-64"
        );
        let program = ReadCache::new(File::open(format!("/proc/{}/exe", self.process))?);
        let program = Program::parse(&program)?;
        let text = program.section_by_name(".text").context("no code")?;
        let mut symbols = program.dynamic_symbols();
        let begin = symbols.find(|symbol| symbol.name() == Ok(BEGIN));
        let begin = begin.context("no beginning")?.address();
        let is_called = text.data()?.windows(5).zip(text.address()..);
        let is_called = is_called.filter(|(code, _)| code[0] == CALL);
        let is_called = is_called.map(|(code, at)| {
            let far = i32::from_le_bytes([code[1], code[2], code[3], code[4]]);
            (at + 5).wrapping_add_signed(far.into())
        });
        ensure!(
            is_called.into_iter().any(|called| called == begin),
            "this PostgreSQL is built in a way that is not known here: nothing calls its {BEGIN}"
        );
        Ok(())
    }

    /// The transaction that the backend is in becomes its last one.
    ///
    /// Who says something later would say it to a machine that is thrown away:
    /// he would read what was, and be told that he has written.
    fn make_it_the_last(&self) -> Result<()> {
        let memory = format!("/proc/{}/mem", self.process);
        let memory = OpenOptions::new().write(true).open(memory)?;
        // Who says nothing more does not stay: a session that has been idle for
        // a millisecond, outside of a transaction, ends.
        memory.write_all_at(&1_u32.to_le_bytes(), self.place("IdleSessionTimeout"))?;
        // Who is faster than that, or has sent more together with the last words
        // of this transaction, does not get into another: what they all begin
        // with now does what PostgreSQL does when somebody terminates a session.
        let begin = self.place(BEGIN);
        let mut code: Vec<u8> = vec![];
        let far = |to: &str, from: usize| -> Result<[u8; 4]> {
            let from = begin + u64::try_from(from)?;
            let far = self.place(to).wrapping_sub(from).cast_signed();
            Ok(i32::try_from(far)?.to_le_bytes())
        };
        for flag in ["ProcDiePending", "InterruptPending"] {
            let next = code.len() + 10;
            code.extend([0xc7, 0x05]); // mov dword ptr [rip + far], 1
            code.extend(far(flag, next)?);
            code.extend(1_u32.to_le_bytes());
        }
        let next = code.len() + 5;
        code.push(JUMP);
        code.extend(far("ProcessInterrupts", next)?);
        Ok(memory.write_all_at(&code, begin)?)
    }
}

struct Connection {
    /// Nothing for one over IPv6.
    flow: Option<Flow>,
    inode: u64,
    is_over: bool,
}

/// All TCP connections of a process's network.
fn connections(process: &str) -> Result<Vec<Connection>> {
    let mut all = vec![];
    for table in ["tcp", "tcp6"] {
        let table = fs::read_to_string(format!("/proc/{process}/net/{table}")).unwrap_or_default();
        for line in table.lines().skip(1) {
            let words: Vec<_> = line.split_whitespace().collect();
            let [_, own, peer, state, .., inode] = words.get(..10).unwrap_or_default() else {
                bail!("an odd line of the kernel's: {line}");
            };
            if *state == "0A" {
                continue; // it listens
            }
            all.push(Connection {
                flow: end(own)
                    .zip(end(peer))
                    .map(|(machine, peer)| Flow { machine, peer }),
                inode: inode.parse()?,
                is_over: *state == "06",
            });
        }
    }
    Ok(all)
}

/// One end, as the kernel writes it: an IPv4 address, by itself or in one of
/// IPv6.
fn end(text: &str) -> Option<SocketAddrV4> {
    let (address, port) = text.split_once(':')?;
    let address = match address.len() {
        8 => address,
        _ => address.strip_prefix("0000000000000000FFFF0000")?,
    };
    let address = u32::from_str_radix(address, 16).ok()?.to_ne_bytes();
    Some(SocketAddrV4::new(
        address.into(),
        u16::from_str_radix(port, 16).ok()?,
    ))
}

/// A backend's one TCP connection. More than one is refused, the copy could
/// not go on with the others.
fn connection(pid: u32) -> Result<Flow> {
    let mut own = vec![];
    for file in fs::read_dir(format!("/proc/{pid}/fd"))?.flatten() {
        let Ok(target) = fs::read_link(file.path()) else {
            continue; // closed meanwhile
        };
        let target = target.to_string_lossy();
        if let Some(inode) = target.strip_prefix("socket:[") {
            own.push(inode.trim_end_matches(']').parse::<u64>()?);
        }
    }
    let mut all = connections(&pid.to_string())?;
    all.retain(|one| own.contains(&one.inode));
    ensure!(
        all.len() == 1,
        "the session has {} TCP connections, and only one can go with it",
        all.len()
    );
    all[0]
        .flow
        .context("the session's connection is not over IPv4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_are_read_as_the_kernel_writes_them() {
        let end = |text| end(text).map(|end| end.to_string());
        assert_eq!(end("0200400A:1538").unwrap(), "10.64.0.2:5432");
        let mapped = "0000000000000000FFFF00000200400A:C0A8";
        assert_eq!(end(mapped).unwrap(), "10.64.0.2:49320");
        assert_eq!(end("00000000000000000000000001000000:1538"), None);
    }

    #[test]
    fn a_connection_of_our_own_is_found() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ours = std::net::TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let address = |address| match address {
            std::net::SocketAddr::V4(address) => address,
            std::net::SocketAddr::V6(_) => unreachable!("bound to IPv4"),
        };
        let flow = Flow {
            machine: address(ours.local_addr().unwrap()),
            peer: address(ours.peer_addr().unwrap()),
        };
        let mut other = flow;
        other.peer.set_port(1);
        let flows = vec![other, flow];
        assert_eq!(run(&Errand::Has { flows }).unwrap(), flow.to_string());
        assert_eq!(connection(std::process::id()).unwrap(), flow);
        drop(ours);
        let _ = door.accept();
        assert!(connection(std::process::id()).is_err());
    }
}
