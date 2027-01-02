//! What every command that makes a copy shares: its journal, the one who comes
//! after a crash, and the tidying up.
//!
//! Everything made for a cut bears the cut's name, so it is found again
//! without a list of what was made.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Error, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::files::Written;
use crate::{split, valve, vx};

pub struct Clock(Instant);

impl Clock {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    pub fn say(&self, what: impl std::fmt::Display) {
        say!("{:8.3} s  {what}", self.0.elapsed().as_secs_f64());
    }
}

/// A place where the tests kill this program.
pub fn step(name: &str) {
    if std::env::var("CLEAVE_DIE_AT").is_ok_and(|at| at == name) {
        note!("killed at: {name}");
        // SAFETY: kill and getpid have no conditions.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    }
}

/// What one who comes after a crash has to know.
#[derive(Serialize, Deserialize)]
pub struct Cut {
    pub number: u32,
    /// What everything made for this cut is called.
    pub name: String,
    /// The original.
    pub machine: String,
    pub work: Work,
}

#[derive(Serialize, Deserialize)]
pub struct Work {
    pub split: split::Away,
}

/// A copy that nobody needs any more, and that has written something that is nowhere else. It is
/// switched off, and has its disks still.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    /// The original.
    of: String,
    pub copy: String,
    /// What it has written, or why that is not known.
    files: Result<Written, String>,
}

impl Kept {
    /// Whether the copy has to be kept, from what it says of its files, if anybody can ask it.
    pub fn of(machine: &str, copy: &str, files: Result<Written>) -> Option<Self> {
        let files = files.map_err(|why| format!("{why:#}"));
        let has_none = files.as_ref().is_ok_and(|files| files.many == 0);
        (!has_none).then(|| Self {
            of: machine.to_owned(),
            copy: copy.to_owned(),
            files,
        })
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { of, copy, files } = self;
        write!(out, "the copy {copy} of {of} is switched off, and kept: ")?;
        match files {
            Ok(files) => write!(
                out,
                "what it has written the original does not have: {files}"
            )?,
            Err(why) => write!(out, "whether it has written something is not known: {why}")?,
        }
        write!(out, ". `vx machine remove {copy} --disks all` removes it")
    }
}

/// What a cut of this name has left, if it has.
pub fn kept(name: &str) -> Option<Kept> {
    let text = fs::read(journals().join(name).with_extension("kept")).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Says which copies are kept, of this machine or of all. One that somebody has removed is
/// forgotten.
pub fn say_kept(machine: Option<&str>) -> Result<()> {
    for entry in fs::read_dir(journals()).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_str().and_then(|name| name.strip_suffix(".kept"));
        let Some(kept) = name.and_then(kept) else {
            continue;
        };
        if machine.is_some_and(|machine| machine != kept.of) {
            continue;
        }
        if vx::phase(&kept.copy)?.is_some() {
            note!("{kept}");
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Whoever has this works on the cut; it is let go of when its holder dies.
pub type Hold = File;

/// Where root's journals are.
const ROOTS: &str = "/var/lib/cleave";

fn journals() -> PathBuf {
    // SAFETY: geteuid has no conditions.
    match std::env::var_os("HOME") {
        Some(home) if unsafe { libc::geteuid() } != 0 => {
            PathBuf::from(home).join(".local/state/cleave")
        }
        _ => PathBuf::from(ROOTS),
    }
}

fn path(number: u32) -> PathBuf {
    journals().join(format!("{number}.json"))
}

fn door(number: u32) -> Result<File> {
    let mut options = OpenOptions::new();
    let options = options.create(true).append(true);
    Ok(options.open(journals().join(format!("{number}.lock")))?)
}

/// The hold, if nobody has it.
pub fn free(number: u32) -> Result<Option<Hold>> {
    let door = door(number)?;
    let is_free = door.try_lock().is_ok();
    Ok(is_free.then_some(door))
}

/// Whoever has this is the only one to change a journal: what somebody else has
/// written since he read it would be lost. For no longer than that.
fn turn() -> Result<File> {
    fs::create_dir_all(journals())?;
    let turn = File::open(journals())?;
    turn.lock()?;
    Ok(turn)
}

fn hold(number: u32) -> Result<Hold> {
    let door = door(number)?;
    door.lock()?;
    Ok(door)
}

/// The first number that is nobody's. What root has begun may be known to the valve
/// without a journal. Nobody else has anything there, or may look.
fn unused() -> Result<u32> {
    let is_root = journals() == Path::new(ROOTS);
    for number in 1..u32::MAX {
        if !path(number).exists() && !(is_root && valve::knows(number)?) {
            return Ok(number);
        }
    }
    bail!("no number left")
}

impl Cut {
    pub fn begin(machine: &str, split: split::Away) -> Result<(Self, Hold)> {
        fs::create_dir_all(journals())?;
        let gate = hold(0)?; // for choosing a number
        let number = unused()?;
        let own = hold(number)?;
        let cut = Self {
            number,
            name: format!(
                "cleave-{number}-{}",
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
            ),
            machine: machine.to_owned(),
            work: Work { split },
        };
        cut.write()?;
        drop(gate);
        cut.come_after()?;
        Ok((cut, own))
    }

    /// The journal, for whoever comes after.
    pub fn write(&self) -> Result<()> {
        let path = path(self.number);
        let new = path.with_extension("new");
        let file = File::create(&new)?;
        serde_json::to_writer(&file, self)?;
        file.sync_all()?;
        fs::rename(&new, &path)?;
        // Without this an older one may be there again once the power has been lost, and
        // it would be told by that what is still to be done.
        File::open(journals())?.sync_all()?;
        Ok(())
    }

    /// Changes what the journal says, if there is one.
    pub fn change(number: u32, how: impl FnOnce(&mut Self) -> Result<()>) -> Result<Option<()>> {
        let _turn = turn()?;
        let Some(mut cut) = Self::read(number)? else {
            return Ok(None);
        };
        how(&mut cut)?;
        cut.write()?;
        Ok(Some(()))
    }

    /// What the journal says, if there is one.
    pub fn read(number: u32) -> Result<Option<Self>> {
        match fs::read(path(number)) {
            Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Starts the one who comes after: it waits for the hold, which it gets when
    /// this program ends, however it ends.
    pub fn come_after(&self) -> Result<()> {
        /// Whether the tests have had one of them killed.
        static KILLED: AtomicBool = AtomicBool::new(false);
        let log = File::create(path(self.number).with_extension("log"))?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .env_remove("CLEAVE_DIE_AT")
            .env_remove("CLEAVE_DIE_AFTER");
        if let Some(at) = std::env::var_os("CLEAVE_DIE_AFTER")
            && !KILLED.swap(true, Ordering::Relaxed)
        {
            command.env("CLEAVE_DIE_AT", at);
        }
        command
            .args(["settle", "--until-done", &self.number.to_string()])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .context("starting the one who comes after")?;
        Ok(())
    }

    /// Takes the address and the program out of the machine again. If whoever brought the
    /// program was killed in the middle of that it does not run. Then it has kept nothing.
    pub fn leave(&self, place: &str, address: Ipv4Addr, runs: bool) -> Result<()> {
        let machine = &self.machine;
        if !runs {
            note!("{machine} does not run: {place} is left in it");
            return Ok(());
        }
        vx::inside(
            machine,
            &format!(
                "cd '{place}' || exit 0; [ ! -x cleave ] || \
                 ./cleave clients release {address} '{place}' || [ ! -e keeps ] && \
                 rm -rf '{place}' && {{ sync || true; }}"
            ),
        )
        .context("tidying up in the machine")?;
        Ok(())
    }

    /// Removes everything that was made for the cut and still has its name, but a copy that is
    /// kept, and its disks: that is switched off.
    pub fn clean(&self, kept: Option<&Kept>) -> Result<()> {
        let kept = kept.map(|kept| &*kept.copy);
        let long = Duration::from_secs(30);
        let pause = Duration::from_millis(300);
        // Twice: an order of a killed command may still have been on its way.
        for round in 0..2 {
            if round > 0 {
                thread::sleep(Duration::from_secs(1));
            }
            for port in vx::called("port", &self.name)? {
                vx::until(long, pause, || vx::run(&["port", "release", &port]))?;
            }
            let mut keeps = HashSet::new();
            for machine in vx::called("machine", &self.name)? {
                if kept == Some(&*machine) {
                    vx::halt(&machine).context("switching the copy off")?;
                    keeps = vx::disks(&machine)?;
                    continue;
                }
                vx::until(long, pause, || {
                    let _ = vx::run(&["machine", "stop", &machine]);
                    vx::run(&["machine", "remove", &machine, "--disks", "all"])
                })?;
            }
            vx::keep_nowhere(&self.name)?;
            for kind in ["disk", "point", "network"] {
                for id in vx::called(kind, &self.name)? {
                    if keeps.contains(&id) {
                        continue;
                    }
                    vx::until(long, pause, || vx::run(&[kind, "remove", &id]))?;
                }
            }
        }
        Ok(())
    }

    /// What to say when it could not be settled at once.
    pub fn stays_open(&self, why: &Error) -> String {
        format!(
            "cut {} is not settled yet, and is tried again until it is: {why:#}",
            self.number
        )
    }

    /// Nothing is left to do, but for whoever wants to have what is kept.
    pub fn end(&self, kept: Option<&Kept>) -> Result<()> {
        let _turn = turn()?;
        if let Some(kept) = kept {
            let file = File::create(journals().join(&self.name).with_extension("kept"))?;
            serde_json::to_writer(&file, kept)?;
            file.sync_all()?;
        }
        let path = path(self.number);
        let _ = fs::remove_file(path.with_extension("log"));
        fs::remove_file(path)?;
        File::open(journals())?.sync_all()?;
        Ok(())
    }
}

/// Whether nothing is open but this one.
pub fn is_alone(number: u32) -> bool {
    numbers().iter().all(|one| *one == number)
}

/// The last that the one who stays with a cut has said.
pub fn said(number: u32) -> String {
    let log = fs::read_to_string(path(number).with_extension("log"));
    let log = log.unwrap_or_default();
    log.lines().last().unwrap_or_default().to_owned()
}

/// The numbers of all cuts that have a journal.
fn numbers() -> Vec<u32> {
    let all = fs::read_dir(journals()).into_iter().flatten().flatten();
    let mut numbers: Vec<u32> = all
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".json")?.parse().ok()
        })
        .collect();
    numbers.sort_unstable();
    numbers
}

/// All cuts that have a journal.
pub fn all() -> impl Iterator<Item = Cut> {
    numbers().into_iter().filter_map(|one| Cut::read(one).ok()?)
}

/// Those of a machine, the one that was begun first ahead. Their numbers do not say that.
pub fn of(machine: &str) -> Vec<Cut> {
    let mut all: Vec<Cut> = all().filter(|cut| cut.machine == machine).collect();
    all.sort_by_key(|cut| cut.work.split.begun());
    all
}

/// Finishes or undoes what killed commands left.
pub fn settle(only: Option<u32>) -> Result<()> {
    if let Some(number) = only {
        match Cut::read(number)? {
            // Somebody stays with it as long as it stands.
            Some(cut) if split::stands(&cut)? && free(number)?.is_none() => {
                return describe(&cut);
            }
            _ => return settle_and_say(number, &hold(number)?),
        }
    }
    say_kept(None)?;
    let numbers = numbers();
    if numbers.is_empty() {
        let at = journals();
        say!("nothing is open in {}", at.display());
        if at != Path::new(ROOTS) {
            say!("what root has begun is settled by root: in {ROOTS}");
        }
    }
    let mut open = 0;
    for number in numbers {
        // One whose machine does not answer is not in the way of the others,
        // nor is one that is still going on.
        let done = match (free(number)?, Cut::read(number)?) {
            (Some(own), _) => settle_and_say(number, &own),
            (None, Some(cut)) => match split::stands(&cut) {
                Ok(true) => describe(&cut),
                Ok(false) => Err(anyhow!("somebody is at it")),
                Err(error) => Err(error),
            },
            (None, None) => Err(anyhow!("somebody is at it")),
        };
        if let Err(error) = done {
            note!("cut {number}: {error:#}");
            open += 1;
        }
    }
    ensure!(open == 0, "{open} not settled");
    Ok(())
}

/// The one who comes after: whatever is in the way now, may not be for long.
pub fn come_after(number: u32) {
    let mut pause = Duration::from_secs(1);
    let mut before = String::new();
    let mut since = Instant::now();
    while let Err(error) = hold(number).and_then(|hold| settle_one(number, &hold, true)) {
        // It stays for as long as the copy does, which may be weeks.
        if since.elapsed() > Duration::from_mins(2) {
            (pause, before) = (Duration::from_secs(1), String::new());
        }
        let error = format!("{error:#}");
        if error != before {
            note!("{error}");
            before = error;
        }
        thread::sleep(pause);
        pause = Duration::from_mins(1).min(pause * 2);
        since = Instant::now();
    }
}

fn describe(cut: &Cut) -> Result<()> {
    split::describe(cut, &cut.work.split)
}

/// Settles one for somebody who asks, and says how it is if it stands from now on.
fn settle_and_say(number: u32, own: &Hold) -> Result<()> {
    settle_one(number, own, false)?;
    match Cut::read(number)? {
        Some(cut) if split::stands(&cut)? => describe(&cut),
        _ => Ok(()),
    }
}

/// Settles one, and stays with it for as long as something may be left to do.
pub fn settle_one(number: u32, _own: &Hold, stay: bool) -> Result<()> {
    let Some(cut) = Cut::read(number)? else {
        return Ok(()); // it came to its end by itself
    };
    split::settle(&cut, &cut.work.split, stay)
}
