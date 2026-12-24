//! What every command that makes a copy shares: its journal, the one who comes
//! after a crash, and the tidying up.
//!
//! Everything made for a cut bears the cut's name, so it is found again
//! without a list of what was made.

use std::fs::{self, File, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{lift, off, valve, vx};

pub struct Clock(Instant);

impl Clock {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    pub fn say(&self, what: impl std::fmt::Display) {
        println!("{:8.3} s  {what}", self.0.elapsed().as_secs_f64());
    }
}

/// A place where the tests kill this program.
pub fn step(name: &str) {
    if std::env::var("CLEAVE_DIE_AT").is_ok_and(|at| at == name) {
        eprintln!("killed at: {name}");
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

fn journals() -> PathBuf {
    // SAFETY: geteuid has no conditions.
    match std::env::var_os("HOME") {
        Some(home) if unsafe { libc::geteuid() } != 0 => {
            PathBuf::from(home).join(".local/state/cleave")
        }
        _ => PathBuf::from("/var/lib/cleave"),
    }
}

fn path(number: u32) -> PathBuf {
    journals().join(format!("{number}.json"))
}

fn hold(number: u32) -> Result<Hold> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(journals().join(format!("{number}.lock")))?;
    file.lock()?;
    Ok(file)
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
            .args(["settle", &number.to_string()])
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
    let numbers: Vec<u32> = match only {
        Some(number) => vec![number],
        None => fs::read_dir(journals())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                name.to_str()?.strip_suffix(".json")?.parse().ok()
            })
            .collect(),
    };
    let mut open = 0;
    for number in numbers {
        // One whose machine does not answer is not in the way of the others.
        if let Err(error) = settle_one(number) {
            eprintln!("cut {number}: {error:#}");
            open += 1;
        }
    }
    ensure!(open == 0, "{open} could not be settled");
    Ok(())
}

fn settle_one(number: u32) -> Result<()> {
    let _own = hold(number)?;
    let Ok(text) = fs::read(path(number)) else {
        return Ok(()); // it came to its end by itself
    };
    let cut: Cut = serde_json::from_slice(&text)?;
    match &cut.work {
        Work::Lift(away) => lift::settle(&cut, away),
        Work::Off(away) => off::settle(&cut, away).map(drop),
    }
}
