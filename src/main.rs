//! Hands an open connection, and the work behind it, from a running Virtax
//! machine to its copy.

mod cut;
mod half;
mod lift;
mod netlink;
mod off;
mod protocol;
mod valve;
mod vx;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};

use valve::Flow;

#[derive(Parser)]
#[command(version, about)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Hand a session of a PostgreSQL machine, on its open connection, to a
    /// copy of the machine. Runs as root on the machine's worker, with vx
    Lift(lift::Order),
    /// Hand containers of a machine, with everything they have open, to a copy
    /// of the machine. Runs anywhere, with vx
    Off(off::Order),
    /// Finish or undo what a killed lift or off left, whichever way it was
    /// decided
    Settle {
        /// Only this one, once nobody else is at it
        cut: Option<u32>,
    },
    /// What runs inside the machine during an off
    #[command(hide = true)]
    Half { place: PathBuf, order: String },
    /// The name of a machine's tap on its worker
    Tap {
        machine: String,
        #[arg(default_value = "eth0")]
        net: String,
        #[arg(long, default_value = "virtax-x")]
        prefix: String,
    },
    /// Put the valve on the tap of a machine whose connections may leave
    Guard { tap: String },
    /// Put a copy behind the fence as soon as its tap is there
    Fence {
        tap: String,
        /// Give up after this many milliseconds
        #[arg(long, default_value_t = 10_000)]
        patience: u64,
    },
    /// Hold connections: nobody speaks on them until they are given or sent home
    Hold {
        cut: u32,
        tap: String,
        /// machine:port=peer:port
        #[arg(required = true)]
        flows: Vec<Flow>,
    },
    /// Give the held connections to the copy
    Give {
        cut: u32,
        /// The copy's tap
        tap: String,
        /// The copy's own address
        copy: Ipv4Addr,
    },
    /// Give the held connections back to the original, as if nothing had been
    Home { cut: u32 },
    /// Forget a cut whose connections are over
    Forget { cut: u32 },
    /// Show who owns what, and what the valve saw
    Show,
}

/// CLOCK_MONOTONIC in nanoseconds, the clock of the valve's own times.
fn monotonic() -> Result<u64> {
    let uptime = std::fs::read_to_string("/proc/timer_list").ok();
    if let Some(now) = uptime.as_deref().and_then(|text| {
        text.lines()
            .find_map(|line| line.strip_prefix("now at "))
            .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
    }) {
        return Ok(now);
    }
    let uptime = std::fs::read_to_string("/proc/uptime")?;
    let seconds: f64 = uptime
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .parse()?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an uptime"
    )]
    Ok((seconds * 1e9) as u64)
}

fn main() -> Result<()> {
    match Arguments::parse().command {
        Command::Lift(order) => lift::lift(&order)?,
        Command::Off(order) => off::off(&order)?,
        Command::Settle { cut } => cut::settle(cut)?,
        Command::Half { place, order } => match &*order {
            "prepare" => half::prepare(&place)?,
            "serve" => half::serve(&place)?,
            order => println!("{}", half::ask(&place, order)?),
        },
        Command::Tap {
            machine,
            net,
            prefix,
        } => println!("{}", valve::tap_name(&prefix, &machine, &net)),
        Command::Guard { tap } => valve::guard_original(&tap)?,
        Command::Fence { tap, patience } => {
            let fence = valve::fence(&tap, Duration::from_millis(patience))?;
            println!(
                "the fence is up on {tap}, waited {:.1} ms, {} frames had passed",
                fence.waited.as_secs_f64() * 1e3,
                fence.before
            );
            anyhow::ensure!(fence.before == 0, "the fence was late: this copy has to go");
        }
        Command::Hold { cut, tap, flows } => valve::hold(cut, &tap, &flows)?,
        Command::Give { cut, tap, copy } => valve::give(cut, &tap, None, copy)?,
        Command::Home { cut } => valve::home(cut)?,
        Command::Forget { cut } => valve::forget(cut)?,
        Command::Show => valve::show(monotonic()?)?,
    }
    Ok(())
}
