//! Virtax, by its own command line.

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;

fn command(words: &[&str]) -> Command {
    let mut command = Command::new(std::env::var_os("CLEAVE_VX").unwrap_or_else(|| "vx".into()));
    command.args(words).stdin(Stdio::null());
    // SAFETY: prctl is async-signal-safe. What a killed lift had begun must
    // not go on beside the one who cleans up after it.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    command
}

pub fn bytes(words: &[&str]) -> Result<Vec<u8>> {
    let output = command(words).output().context("vx does not start")?;
    if !output.status.success() {
        bail!(
            "vx {}: {}",
            words.iter().take(3).copied().collect::<Vec<_>>().join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

pub fn run(words: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&bytes(words)?).trim().to_owned())
}

pub fn json(words: &[&str]) -> Result<Value> {
    let mut all = words.to_vec();
    all.push("--json");
    serde_json::from_slice(&bytes(&all)?).context("vx answered something other than JSON")
}

pub fn text(value: &Value, field: &str) -> Result<String> {
    value[field]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("vx says nothing of {field}"))
}

/// Makes something, and answers its id.
pub fn make(words: &[&str]) -> Result<String> {
    text(&json(words)?, "id")
}

/// Runs a shell script inside a machine.
pub fn inside(machine: &str, script: &str) -> Result<String> {
    run(&[
        "machine",
        "exec",
        "--no-terminal",
        machine,
        "--",
        "sh",
        "-c",
        script,
    ])
}

/// The ids of what is called `name` among the machines, disks, points or
/// networks.
pub fn called(kind: &str, name: &str) -> Result<Vec<String>> {
    let all = json(&[kind, "list"])?;
    Ok(all[format!("{kind}s")]
        .as_array()
        .with_context(|| format!("vx {kind} list has another shape"))?
        .iter()
        .filter(|one| one["name"] == name)
        .filter_map(|one| Some(one["id"].as_str()?.to_owned()))
        .collect())
}

/// Tries until it works or the time is up.
pub fn until<T>(
    patience: Duration,
    pause: Duration,
    mut attempt: impl FnMut() -> Result<T>,
) -> Result<T> {
    let start = Instant::now();
    loop {
        match attempt() {
            Ok(done) => return Ok(done),
            Err(error) if start.elapsed() > patience => return Err(error),
            Err(_) => thread::sleep(pause),
        }
    }
}
