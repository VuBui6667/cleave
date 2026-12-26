//! `cleave part`: ends the tunnel that an off has left between two machines.
//!
//! The halves do it (half/joined.rs), and would do it by themselves as soon as
//! one of the machines starts again. If only one of them has been told, the
//! other one finds that out.

use std::net::Ipv4Addr;

use anyhow::{Context, Result, ensure};
use clap::Args;

use crate::cut::{Clock, step};
use crate::vx::{self, Machine};

#[derive(Args)]
pub struct Order {
    /// Either of the machines, by name or id. If it is joined to several, it
    /// parts from all of them
    machine: String,
    /// Also when connections are open through the tunnel: they end, and whoever
    /// opens them again is led to the other machine
    #[arg(long)]
    cut: bool,
}

/// A half that watches over a tunnel.
struct Side {
    machine: Machine,
    place: String,
}

impl Side {
    /// Tells it something, unless it has parted by itself meanwhile.
    fn tell(&self, order: &str) -> Result<String> {
        let place = &self.place;
        let gone = format!("[ ! -e '{place}/places' ] && echo parted");
        let tell = format!("'{place}/cleave' half '{place}' {order}");
        vx::inside(
            &self.machine.id,
            &format!("{{ {gone}; }} || {tell} || {{ {gone}; }}"),
        )
    }
}

pub fn part(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let machine = Machine::running(&order.machine)?;
    let places = vx::inside(
        &machine.id,
        "for one in /var/lib/cleave/*/joined; do [ ! -e \"$one\" ] || echo \"${one%/joined}\"; done",
    )?;
    let mut several = 0;
    for place in places.lines() {
        let own = Side {
            machine: Machine::running(&machine.id)?,
            place: place.to_owned(),
        };
        let who = own.tell("who")?;
        let Some((role, other)) = who.split_once(' ') else {
            continue; // the machine has started again since then
        };
        let other: Ipv4Addr = other.parse().context("a half says something else")?;
        let there = vx::at(&machine.network, other)?.map(|machine| Side {
            machine,
            place: place.to_owned(),
        });
        let name = there.as_ref().map_or_else(
            || format!("the machine at {other}, which does not run"),
            |there| there.machine.name.clone(),
        );
        // The copy first: nearly all that is open has an end there.
        let mut sides: Vec<&Side> = there.iter().chain([&own]).collect();
        if role == "copy" {
            sides.reverse();
        }
        for side in &sides {
            if order.cut {
                // Before either has parted: both ends are to hear of it.
                side.tell("cut")?;
            } else {
                let open = side.tell("open")?;
                ensure!(
                    open.is_empty() || open == "parted",
                    "{} still has connections open through the tunnel, with {open}. \
                     `cleave part {} --cut` ends them",
                    side.machine.name,
                    order.machine
                );
            }
        }
        for side in &sides {
            for note in side.tell("part")?.lines().skip(1) {
                note!("in {}: {note}", side.machine.name);
            }
            step("one-parted");
        }
        clock.say(format_args!("{} and {name} have parted", machine.name));
        several += 1;
    }
    if several == 0 {
        say!("{} is joined to no other machine", machine.name);
    }
    Ok(())
}
