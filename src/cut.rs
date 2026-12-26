//! What every command that makes a copy shares: its journal, the one who comes
//! after a crash, and the tidying up.
//!
//! Everything made for a cut bears the cut's name, so it is found again
//! without a list of what was made.

use std::fs::{self, File, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Error, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};

use crate::{lift, off, valve, vx};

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
#[serde(rename_all = "lowercase")]
pub enum Work {
    Lift(lift::Away),
    Off(off::Away),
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

fn hold(number: u32) -> Result<Hold> {
    let door = door(number)?;
    door.lock()?;
    Ok(door)
}

impl Cut {
    pub fn begin(machine: &str, work: Work) -> Result<(Self, Hold)> {
        fs::create_dir_all(journals())?;
        let gate = hold(0)?; // for choosing a number
        let number = (1..)
            .find(|number| !path(*number).exists() && valve::owner(*number).is_none())
            .context("no number left")?;
        let own = hold(number)?;
        let cut = Self {
            number,
            name: format!(
                "cleave-{number}-{}",
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
            ),
            machine: machine.to_owned(),
            work,
        };
        let path = path(number);
        let new = path.with_extension("new");
        let file = File::create(&new)?;
        serde_json::to_writer(&file, &cut)?;
        file.sync_all()?;
        fs::rename(&new, &path)?;
        drop(gate);
        // The one who comes after: it waits for the hold, which it gets when
        // this program ends, however it ends.
        let log = File::create(path.with_extension("log"))?;
        Command::new(std::env::current_exe()?)
            .args(["settle", "--until-done", &number.to_string()])
            .env_remove("CLEAVE_DIE_AT")
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .context("starting the one who comes after")?;
        Ok((cut, own))
    }

    /// Removes everything that was made for the cut and still has its name.
    pub fn clean(&self) -> Result<()> {
        let long = Duration::from_secs(30);
        let pause = Duration::from_millis(300);
        // Twice: an order of a killed command may still have been on its way.
        for round in 0..2 {
            if round > 0 {
                thread::sleep(Duration::from_secs(1));
            }
            for machine in vx::called("machine", &self.name)? {
                vx::until(long, pause, || {
                    let _ = vx::run(&["machine", "stop", &machine]);
                    vx::run(&["machine", "remove", &machine, "--disks", "all"])
                })?;
            }
            for kind in ["disk", "point", "network"] {
                for id in vx::called(kind, &self.name)? {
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

    /// Nothing is left to do.
    pub fn end(&self) -> Result<()> {
        let path = path(self.number);
        let _ = fs::remove_file(path.with_extension("log"));
        fs::remove_file(path)?;
        Ok(())
    }
}

/// Finishes or undoes what killed commands left.
pub fn settle(only: Option<u32>) -> Result<()> {
    if let Some(number) = only {
        return settle_one(number, &hold(number)?);
    }
    let all = fs::read_dir(journals()).into_iter().flatten().flatten();
    let mut numbers: Vec<u32> = all
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".json")?.parse().ok()
        })
        .collect();
    numbers.sort_unstable();
    if numbers.is_empty() {
        let at = journals();
        say!("nothing is open in {}", at.display());
        if at != Path::new(ROOTS) {
            say!("what root has begun, as every `lift`, is settled by root: in {ROOTS}");
        }
    }
    let mut open = 0;
    for number in numbers {
        // One whose machine does not answer is not in the way of the others,
        // nor is one that is still going on.
        let door = door(number)?;
        let done = match door.try_lock() {
            Ok(()) => settle_one(number, &door),
            Err(_) => Err(anyhow!("somebody is at it")),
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
    while let Err(error) = hold(number).and_then(|hold| settle_one(number, &hold)) {
        let error = format!("{error:#}");
        if error != before {
            note!("{error}");
            before = error;
        }
        thread::sleep(pause);
        pause = Duration::from_mins(1).min(pause * 2);
    }
}

fn settle_one(number: u32, _own: &Hold) -> Result<()> {
    let Ok(text) = fs::read(path(number)) else {
        return Ok(()); // it came to its end by itself
    };
    let cut: Cut = serde_json::from_slice(&text)?;
    match &cut.work {
        Work::Lift(away) => lift::settle(&cut, away),
        Work::Off(away) => off::settle(&cut, away).map(drop),
    }
}
