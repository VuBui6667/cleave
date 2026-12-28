//! Hands an open connection, and the work behind it, from a running Virtax
//! machine to its copy.

#![deny(clippy::print_stdout, clippy::print_stderr)]

/// Says something, unless nobody can hear it: a terminal that is gone or a log
/// on a full disk is no reason to stop halfway.
macro_rules! say {
    ($($what:tt)*) => {{ let _ = std::io::Write::write_fmt(&mut std::io::stdout(), format_args!("{}\n", format_args!($($what)*))); }};
}
/// The same for what is not an answer.
macro_rules! note {
    ($($what:tt)*) => {{ let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{}\n", format_args!($($what)*))); }};
}

mod backend;
mod clients;
mod container;
mod cut;
mod edge;
mod far;
mod half;
mod held;
mod lift;
mod netlink;
mod off;
mod part;
mod pins;
mod protocol;
mod relay;
mod replace;
mod sockets;
mod split;
mod valve;
mod vx;

use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};

use valve::Flow;

/// The steps of `lift` can be taken by hand as well, which tests do. They are
/// not in the list of commands.
const BY_HAND: &str =
    "One step of lift at a time, for tests: tap, guard, fence, hold, give, home, forget, show.";

#[derive(Parser)]
#[command(version, about, after_help = BY_HAND)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start a machine again with something new on it, such as a new version, and
    /// nobody loses his connection: whoever is connected goes on with a copy, and
    /// whoever comes once it serves again goes to it. Runs as root on the
    /// machine's worker, with vx
    Replace(replace::Order),
    /// Divide a machine: half of the clients that are connected go on with a copy
    /// of it, on their open connections, and new ones go to both. Any server.
    /// Runs as root on the machine's worker, with vx
    Split(split::Order),
    /// End a split: new clients go to the original, and the copy is removed when
    /// those that it has are gone
    Drain(split::Drain),
    /// Finish or undo what a killed command left, whichever way it was decided
    Settle {
        /// Only this one, as soon as nobody else is at it
        cut: Option<u32>,
        /// Again and again, until it is settled
        #[arg(long, hide = true, requires = "cut")]
        until_done: bool,
    },
    /// An experiment: hand containers of a machine, with everything they have open,
    /// to a copy of the machine. Runs anywhere, with vx
    Off(off::Order),
    /// End the tunnel that an off left between a machine and those that left it.
    /// New connections are led to the other machine without it
    Part(part::Order),
    /// An experiment: hand sessions of a PostgreSQL machine, on their open
    /// connections, to a copy of the machine. Runs as root on the machine's worker,
    /// with vx
    Lift(lift::Order),
    /// What runs inside the machine during an off
    #[command(hide = true)]
    Half { place: PathBuf, order: String },
    /// What runs inside the machine during a lift
    #[command(hide = true, subcommand)]
    Backend(backend::Errand),
    /// What runs inside the machine and its copy during a split
    #[command(hide = true, subcommand)]
    Clients(clients::Errand),
    /// What runs on an ingress node, for those who come from outside
    #[command(hide = true, subcommand)]
    Edge(edge::Errand),
    /// The name of a machine's tap on its worker
    #[command(hide = true)]
    Tap {
        machine: String,
        #[arg(default_value = "eth0")]
        net: String,
        #[arg(long, default_value = "virtax-x")]
        prefix: String,
    },
    /// Put the valve on the tap of a machine whose connections may leave
    #[command(hide = true)]
    Guard { tap: String },
    /// Put a copy behind the fence as soon as its tap is there
    #[command(hide = true)]
    Fence {
        tap: String,
        /// Give up after this many milliseconds
        #[arg(long, default_value_t = 10_000)]
        patience: u64,
    },
    /// Hold connections: nobody speaks on them until they are given or sent home
    #[command(hide = true)]
    Hold {
        cut: u32,
        tap: String,
        /// machine:port=peer:port
        #[arg(required = true)]
        flows: Vec<Flow>,
        /// They go home by themselves after this many milliseconds
        #[arg(long)]
        within: Option<u64>,
    },
    /// Give the held connections to the copy
    #[command(hide = true)]
    Give {
        cut: u32,
        /// The copy's tap
        tap: String,
        /// The copy's own address
        copy: Ipv4Addr,
    },
    /// Give the held connections back to the original, as if nothing had been
    #[command(hide = true)]
    Home { cut: u32 },
    /// Forget a cut whose connections are over
    #[command(hide = true)]
    Forget { cut: u32 },
    /// Show who owns which connection on this worker, and what the valve saw
    Show,
}

/// Whoever has asked gets the answer, or hears that there is none.
fn answer(text: &str) -> Result<()> {
    Ok(writeln!(std::io::stdout(), "{text}")?)
}

/// In a machine that has too much to do: connections are held meanwhile, and all
/// that these errands do is little.
fn go_first() {
    // SAFETY: setpriority has no conditions. If it may not, it takes longer.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, -20) };
}

fn main() -> Result<()> {
    // Where a container lived, in the place of its program.
    if let Ok(task) = std::fs::read_to_string(container::LEFT) {
        return relay::run(&task);
    }
    match Arguments::parse().command {
        Command::Split(order) => split::split(&order)?,
        Command::Drain(order) => split::drain(&order)?,
        Command::Replace(order) => replace::replace(&order)?,
        Command::Lift(order) => lift::lift(&order)?,
        Command::Off(order) => off::off(&order)?,
        Command::Part(order) => part::part(&order)?,
        Command::Settle {
            cut: Some(cut),
            until_done: true,
        } => cut::come_after(cut),
        Command::Settle { cut, .. } => cut::settle(cut)?,
        Command::Half { place, order } => match &*order {
            "prepare" => half::prepare(&place)?,
            "serve" => half::serve(&place)?,
            order => answer(&half::ask(&place, order)?)?,
        },
        Command::Backend(errand) => {
            go_first();
            answer(&backend::run(&errand)?)?;
        }
        Command::Clients(errand) => {
            go_first();
            answer(&clients::run(&errand)?)?;
        }
        Command::Edge(errand) => answer(&edge::run(&errand)?)?,
        Command::Tap {
            machine,
            net,
            prefix,
        } => answer(&valve::tap_name(&prefix, &machine, &net))?,
        Command::Guard { tap } => valve::guard_original(&tap, None)?,
        Command::Fence { tap, patience } => {
            let fence = valve::fence(&tap, Duration::from_millis(patience))?;
            say!(
                "the fence is up on {tap}, waited {:.1} ms, {} frames had passed",
                fence.waited.as_secs_f64() * 1e3,
                fence.before
            );
            anyhow::ensure!(fence.before == 0, "the fence was late: this copy has to go");
        }
        Command::Hold {
            cut,
            tap,
            flows,
            within,
        } => {
            let within = within.map(Duration::from_millis);
            valve::hold(cut, &tap, *flows[0].machine.ip(), &flows, within)?;
        }
        Command::Give { cut, tap, copy } => valve::give(cut, &tap, None, copy)?,
        Command::Home { cut } => valve::home(cut)?,
        Command::Forget { cut } => valve::forget(cut)?,
        Command::Show => valve::show()?,
    }
    Ok(())
}
