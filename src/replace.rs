//! `cleave replace`: a machine starts again, with something new on it, and
//! nobody who is connected loses his connection.
//!
//! All of them go to a copy, as with a split, and whoever comes meanwhile does
//! too. Once nobody needs the original any more it is given what is new, and
//! starts again. As soon as somebody serves there whoever comes goes to it, and
//! those who were there before stay with the copy for as long as they like: that
//! is still what the machine was.
//!
//! Only the first part is done by the command. For the others the one who stays
//! with the split goes from stage to stage, and writes each one down before he
//! begins it: whoever comes after him does it again.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::cut::{self, Clock, Cut, step};
use crate::edge::Caller;
use crate::split::{self, Away};
use crate::valve::{self, Flow};
use crate::vx;

/// How long everybody has to come to the copy without the original.
const TO_LEAVE: Duration = Duration::from_secs(60);
/// How long whoever has only begun may take to go on. In that time he is answered
/// three times: one who still says nothing has come by another way, or nobody has
/// begun at all.
const TO_GO_ON: Duration = Duration::from_secs(5);
/// How long other machines have to come to it without the original's worker.
const TO_COME: Duration = Duration::from_secs(20);
/// How often it is looked whether somebody serves there.
const NOW_AND_THEN: Duration = Duration::from_secs(2);
/// How often in a row he has to.
const TO_BE_UP: u32 = 2;
/// How long its tap may take to be there once Virtax says that it runs.
const TO_APPEAR: Duration = Duration::from_secs(5);
/// How long it is tried to have the original on its worker again.
const TO_COME_BACK: Duration = Duration::from_secs(15);
/// How long the original may take to answer once it has started again.
const TO_ANSWER: Duration = Duration::from_secs(60);
/// How long whoever wants to replace it once more waits until the edge knows of the last time.
const TO_BE_KNOWN: Duration = Duration::from_secs(20);
/// How long the original has to have served before the copy may go, in seconds.
const TO_BE_TRUSTED: u64 = 60;
/// How many are named of those who are in the way.
const TO_NAME: usize = 5;
/// How often it is started once more if it has been stopped since. Virtax may do late what it
/// was told before.
const TO_START_AGAIN: u32 = 3;
/// For so many seconds after its start it is that which has stopped it, and not somebody who
/// wants it.
const TO_BE_STOPPED: u64 = 30;
/// For so long it may not be seen that a machine is stopped, though nothing goes on in it.
const TO_END: Duration = Duration::from_secs(2);

#[derive(Args)]
pub struct Order {
    /// The machine, by name or id
    pub machine: String,
    /// The port on which it serves, or more: 80,443
    #[arg(long, required = true, value_delimiter = ',')]
    pub port: Vec<u16>,
    /// The copy, which has everybody who is connected now, goes to this worker
    #[arg(long, value_name = "WORKER")]
    pub to: String,
    /// How to run a command on Virtax's ingress node, such as "ssh ingress-0".
    /// Once for each ingress node
    #[arg(long, value_name = "COMMAND", required = true)]
    pub edge: Vec<String>,
    /// The same for another worker, such as "ssh worker-1", if a machine runs there that
    /// is connected to this one: a database, or a client. It is led to the copy from there,
    /// and without this nothing is done
    #[arg(long, value_name = "COMMAND")]
    pub worker: Vec<String>,
    /// Another port of the machine, or more: whoever is connected by it is cut off when
    /// the machine is stopped. Without this nothing is done while somebody is
    #[arg(long, value_name = "PORT", value_delimiter = ',')]
    pub without: Vec<u16>,
    /// What is done in the machine before it starts again, in a shell, once
    /// nobody is connected to it: such as to install the new version. It may be
    /// done twice
    #[arg(long, value_name = "COMMAND")]
    new: Option<String>,
    /// What has to succeed in the machine, in a shell, before anybody new gets to
    /// it. That somebody listens on the ports is asked for in any case
    #[arg(long, value_name = "COMMAND")]
    ready: Option<String>,
    /// The servers may write files, not only add to them. What the copy writes
    /// from then on is lost when it is removed
    #[arg(long)]
    pub apart: bool,
    /// The servers first answer whoever has asked them something, and nobody may ask
    /// anything new meanwhile: so nothing is done twice. If that takes more than this
    /// many seconds everything stays as it was. It is 3 for servers that are themselves
    /// connected to somebody outside the cluster, and 0, which is not to wait, for all
    /// others: what they have with machines of the cluster goes along
    #[arg(long, value_name = "SECONDS")]
    pub finish: Option<u64>,
    /// Give up, and leave everything as it was, when the connections have been
    /// held for this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 10)]
    pub patience: u64,
    /// Say that the new version does not come up if nobody serves there this many
    /// seconds after it has started
    #[arg(long, value_name = "SECONDS", default_value_t = 60)]
    within: u64,
}

/// What is to become of the original.
#[derive(Clone, Serialize, Deserialize)]
pub struct Next {
    #[serde(default)]
    new: Option<String>,
    #[serde(default)]
    ready: Option<String>,
    stage: Stage,
    /// The original has in its memory what it was doing, for its clients and with others.
    /// The copy goes on with that, and it would be done twice: it says nothing until it
    /// has started again. If it is to be given something new it starts once more, before.
    /// Whether it has something open with anybody just then says nothing about that: it
    /// may be at work, and tell another machine of it later.
    #[serde(default)]
    pub afresh: bool,
    /// The original serves, and the edge has been told.
    #[serde(default)]
    known: bool,
    /// Machines that have been led to the copy, and were not seen to come there.
    #[serde(default)]
    unseen: String,
    /// When it was started the last time, in seconds since 1970, if it has not served since.
    #[serde(default)]
    began: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    /// Everybody goes to the copy, and comes to it without the original.
    Leaves,
    /// It is given what is new.
    New,
    Stops,
    Starts,
    /// It has been started. Since when it serves, in seconds since 1970.
    Started(Option<u64>),
    /// It goes no further until somebody asks for it again, for this reason.
    Waits(String),
}

impl Next {
    fn of(order: &Order) -> Self {
        Self {
            new: order.new.clone(),
            ready: order.ready.clone(),
            stage: Stage::Leaves,
            afresh: true,
            known: false,
            unseen: String::new(),
            began: 0,
        }
    }

    /// Whether it starts again before it is given what is new.
    fn is_first(&self) -> bool {
        self.afresh && self.new.is_some()
    }

    /// Whether whoever comes now is for the original: it is what is new, and is
    /// there. Until then, and whenever it is not, they are the copy's.
    pub fn serves(&self) -> bool {
        matches!(self.stage, Stage::Started(Some(_)))
    }

    /// Whether the edge has not heard yet that it does.
    pub fn is_news(&self) -> bool {
        self.serves() && !self.known
    }

    /// The edge has heard of it.
    pub fn is_known(&mut self) {
        self.known = self.serves();
    }

    /// Whether it has to be known at any time who needs the original.
    pub fn is_about_to_stop(&self) -> bool {
        matches!(self.stage, Stage::Leaves | Stage::New)
    }

    /// Whether the machine may be stopped just now, and is not to be left so.
    pub fn is_between(&self) -> bool {
        matches!(self.stage, Stage::Stops | Stage::Starts)
    }

    /// Whether it has served for long enough that nobody needs the copy for what
    /// may become of it.
    pub fn is_trusted(&self) -> bool {
        matches!(self.stage, Stage::Started(Some(since)) if since + TO_BE_TRUSTED <= split::now())
    }

    /// How far it is, for whoever asks.
    pub fn how(&self) -> String {
        match &self.stage {
            Stage::Leaves => "waits until nobody needs the original".to_owned(),
            Stage::New => "gives the original what is new".to_owned(),
            Stage::Stops | Stage::Starts => "starts the original again".to_owned(),
            Stage::Started(None) => {
                "waits until the original serves, and whoever comes goes to the copy".to_owned()
            }
            Stage::Started(Some(_)) if self.is_news() => {
                "tells the edge that the original serves".to_owned()
            }
            Stage::Started(Some(_)) => "ends when nobody is connected to its copy".to_owned(),
            Stage::Waits(why) => {
                format!("has stopped halfway, and whoever comes goes to the copy: {why}")
            }
        }
    }
}

/// What the one who stays with it knows for as long as he does.
#[derive(Default)]
pub struct Goes {
    /// Since when he waits until nobody needs the original.
    since: Option<Instant>,
    /// Those who have only begun a connection for which it is needed, and since
    /// when that is known.
    begun: HashMap<Flow, Instant>,
    /// Why it was needed the last time.
    why: String,
    /// Who was not waited for any longer.
    unseen: String,
    /// Who gives the original what is new, and whether it has it.
    new: Option<JoinHandle<Result<String>>>,
    is_new: bool,
    /// When he has looked last whether somebody serves there, and how often
    /// somebody did.
    looked: Option<Instant>,
    up: u32,
    /// How often it has been started once more.
    again: u32,
    /// Whether there is something else to be done now.
    pub is_further: bool,
}

/// Who is where, as far as that is known.
pub struct Seen<'a> {
    /// The copy's connections, if it says so.
    pub has: Option<&'a HashSet<Flow>>,
    /// Whether the copy is gone, and what it had.
    pub is_lost: bool,
    /// When it was asked for that, by the kernel's clock.
    pub asked: u64,
    /// Who is led to it at the edge, if everybody new is as well.
    pub led: Option<&'a [Caller]>,
}

impl Goes {
    /// Writes down how far it is, unless somebody has begun anew meanwhile.
    fn is_at(&mut self, cut: &Cut, before: &Next, stage: Stage) -> Result<()> {
        self.is_further = true;
        split::is_done(cut, |away| {
            if let Some(next) = &mut away.next
                && next.stage == before.stage
            {
                match (&before.stage, &stage) {
                    (Stage::Starts, _) => (next.afresh, next.began) = (false, split::now()),
                    // What is new comes after that, for it has not got it yet.
                    (Stage::New, Stage::Starts) => next.afresh = true,
                    // Whoever stops it from now on wants that.
                    (_, Stage::Started(Some(_))) => next.began = 0,
                    _ => {}
                }
                next.unseen.clone_from(&self.unseen);
                (next.stage, next.known) = (stage, false);
            }
        })
    }

    /// Has it started once more if it does not run, though it has been started and nobody has
    /// come to it since. Gives whether it has.
    fn starts_once_more(&mut self, cut: &Cut, before: &Next) -> Result<bool> {
        if self.again >= TO_START_AGAIN || vx::runs(&cut.machine)? {
            return Ok(false);
        }
        self.again += 1;
        note!("the original was started, and has been stopped since: it is started once more");
        self.is_at(cut, before, Stage::Starts)?;
        Ok(true)
    }

    /// What comes next: this, once nobody needs the original. Nothing: it is not
    /// time for it yet.
    fn once_it_may_stop(
        &mut self,
        cut: &Cut,
        away: &Away,
        seen: &Seen,
        then: Stage,
    ) -> Option<Stage> {
        let since = *self.since.get_or_insert_with(Instant::now);
        let is_late = since.elapsed() > TO_LEAVE;
        let why = match self.why_not(cut, away, seen) {
            Ok(None) => String::new(),
            Ok(Some(why)) => why,
            Err(error) => format!("{error:#}"),
        };
        if !why.is_empty() && self.why != why {
            note!("the original is not stopped yet: {why}");
        }
        self.why.clone_from(&why);
        let stage = match why.is_empty() {
            true => then,
            false if seen.is_lost || is_late => Stage::Waits(why),
            false => return None,
        };
        self.since = None;
        Some(stage)
    }

    /// Why the original may not be stopped yet: somebody would notice.
    fn why_not(&mut self, cut: &Cut, away: &Away, seen: &Seen) -> Result<Option<String>> {
        self.unseen.clear();
        if seen.is_lost {
            return Ok(Some(
                "the copy is gone, and who was there with it".to_owned(),
            ));
        }
        let Some(has) = seen.has else {
            return Ok(Some("the copy does not say whom it has".to_owned()));
        };
        let Some(led) = seen.led else {
            return Ok(Some("the edge has not been told".to_owned()));
        };
        let (still, mut begun) = away.still_at(&cut.machine)?;
        // Of those of whom the valve knows, whoever the copy does not is gone, or has begun
        // since it was asked.
        begun.extend(valve::begun_since(cut.number, seen.asked)?);
        let mut open = valve::open(cut.number)?;
        open.retain(|(flow, _)| has.contains(flow));
        let standing: HashSet<Flow> = valve::standing(cut.number)?.into_iter().collect();
        let open = open.into_iter().map(|(flow, _)| flow);
        let (known, others): (Vec<Flow>, Vec<Flow>) = open.partition(|flow| away.is_led(flow, led));
        let (mut others, only_begun): (Vec<Flow>, Vec<Flow>) =
            others.into_iter().partition(|flow| standing.contains(flow));
        // Another machine that has begun just before the edge was told is led there the next
        // time. Until then it comes by the original's tap, and with that gone it would hear
        // nothing more.
        let ours = vx::addresses()?;
        let is_led = |flow: &Flow| away.leads_machines() || !ours.contains(flow.peer.ip());
        others.retain(|flow| away.is_clients(flow) && is_led(flow));
        begun.extend(only_begun);
        self.begun.retain(|flow, _| begun.contains(flow));
        for flow in &begun {
            self.begun.entry(*flow).or_insert_with(Instant::now);
        }
        begun.retain(|flow| self.begun[flow].elapsed() < TO_GO_ON);
        let (still, beside): (Vec<Flow>, Vec<Flow>) =
            still.into_iter().partition(|flow| away.is_clients(flow));
        for (who, why) in [
            (&still, "still at the original"),
            (
                &beside,
                "still at the original, by a port that nobody has named",
            ),
            (&others, "they come to the copy by way of the original"),
            (&begun, "they begin by way of the original"),
        ] {
            if !who.is_empty() {
                return Ok(Some(format!("{why}: {}", names(who))));
            }
        }
        if known.is_empty() {
            return Ok(None);
        }
        // One of them that says nothing at all can do so for a while.
        let is_new = self.since.is_none_or(|at| at.elapsed() < TO_COME);
        let mut late = away.are_late()?;
        late.retain(|flow| away.is_led(flow, led));
        let (silent, late): (Vec<Flow>, Vec<Flow>) = late
            .into_iter()
            .partition(|flow| !is_new && ours.contains(flow.peer.ip()));
        self.unseen = names(&silent);
        Ok((!late.is_empty()).then(|| {
            let names = names(&late);
            format!("they have not come to the copy without the original yet: {names}")
        }))
    }

    /// Does what is to be done now, if it is time for it.
    pub fn on(&mut self, cut: &Cut, away: &Away, next: &Next, seen: &Seen) -> Result<()> {
        self.is_further = false;
        match &next.stage {
            // Whoever wants it to end wants nothing new.
            _ if away.drains && !next.is_between() => {}
            Stage::Leaves => {
                self.is_new = false;
                let then = match next.is_first() {
                    true => Stage::Stops,
                    false => Stage::New,
                };
                if let Some(stage) = self.once_it_may_stop(cut, away, seen, then) {
                    step("left");
                    self.is_at(cut, next, stage)?;
                }
            }
            Stage::New => {
                if let Some(new) = next.new.as_ref().filter(|_| !self.is_new) {
                    let does = self.new.take().unwrap_or_else(|| {
                        // It has started again: nothing is under way in it any more, and it may
                        // need others for that.
                        let may_speak = valve::speaks_again(cut.number);
                        let (machine, new) = (cut.machine.clone(), new.clone());
                        thread::spawn(move || {
                            may_speak?;
                            gives(&machine, &new).inspect_err(|_| ends(&machine))
                        })
                    });
                    if !does.is_finished() {
                        self.new = Some(does);
                        return Ok(());
                    }
                    if let Err(error) = does.join().expect("no panic") {
                        // If it cannot be asked whether it runs, that is not why.
                        if self.starts_once_more(cut, next).unwrap_or(false) {
                            return Ok(());
                        }
                        let why = format!("what is new does not get there: {error:#}");
                        return self.is_at(cut, next, Stage::Waits(why));
                    }
                    self.is_new = true;
                }
                // That may have taken a while, and somebody may have come who needs
                // the original, or the copy may be gone.
                if let Some(stage) = self.once_it_may_stop(cut, away, seen, Stage::Stops) {
                    step("new");
                    self.is_at(cut, next, stage)?;
                }
            }
            // Somebody else may have written that down, and been killed.
            Stage::Stops if seen.is_lost && vx::runs(&cut.machine)? => {
                let why = "the copy is gone, and who was there with it".to_owned();
                self.is_at(cut, next, Stage::Waits(why))?;
            }
            Stage::Stops => {
                self.is_new = false;
                vx::halt(&cut.machine).context("stopping the original")?;
                step("stopped");
                self.is_at(cut, next, Stage::Starts)?;
            }
            Stage::Starts => {
                split::are_known(cut)?;
                start(cut, away).context("starting the original")?;
                step("started");
                (self.looked, self.up) = (None, 0);
                let then = match next.is_first() {
                    true => Stage::New,
                    false => Stage::Started(None),
                };
                self.is_at(cut, next, then)?;
            }
            // Whoever comes is no more for this copy, but for one that was made since.
            Stage::Started(_) if away.past => {}
            Stage::Started(since) => {
                if self.looked.is_some_and(|at| at.elapsed() < NOW_AND_THEN) {
                    return Ok(());
                }
                self.looked = Some(Instant::now());
                // Whoever does not say so is where he was.
                let Some(serves) = split::serves(cut, away) else {
                    return Ok(());
                };
                match since {
                    Some(_) if !serves => {
                        note!(
                            "the original does not serve any more: whoever comes goes to the copy"
                        );
                        self.up = 0;
                        self.is_at(cut, next, Stage::Started(None))?;
                    }
                    Some(_) => {}
                    None if !serves
                        && split::now() < next.began + TO_BE_STOPPED
                        && self.starts_once_more(cut, next)? => {}
                    None => {
                        let is_up = serves && is_ready(cut, next);
                        self.up = if is_up { self.up + 1 } else { 0 };
                        if self.up >= TO_BE_UP {
                            step("up");
                            self.is_at(cut, next, Stage::Started(Some(split::now())))?;
                        }
                    }
                }
            }
            Stage::Waits(_) => {}
        }
        Ok(())
    }
}

/// Starts the original again. Whoever is connected to the copy from another machine
/// still speaks to the original's address, and it is not to tell them that it knows nothing
/// of that. So it is looked for its tap all the while, which gets the valve at once: that is
/// there before the machine has booted. If it has said something by then all the same, that is
/// said. And what it begins itself is not to be taken for one of the copy's.
fn start(cut: &Cut, away: &Away) -> Result<()> {
    let (machine, worker) = (cut.machine.clone(), away.from.clone());
    let starts = move || {
        vx::boot(&machine)?;
        if let Some(worker) = &worker {
            comes_back(&machine, worker);
        }
        Ok(())
    };
    let mut guard = valve::Guard::ready()?;
    let starts = thread::spawn(starts);
    let mut runs = None::<Instant>;
    loop {
        if valve::has_another(&away.tap, cut.number)? {
            let before = guard.put(&away.tap, cut.number, &split::replaced(cut))?;
            valve::knows_all(&away.tap)?;
            step("guarded");
            // Nobody comes to the copy by way of a worker that has started again.
            if before > 0 && !away.is_alone() {
                note!(
                    "the original had said {before} frames before the valve was there: whoever \
                     comes to the copy from another machine may have been told that it is over"
                );
            }
            break;
        }
        if starts.is_finished() {
            if valve::is_here(&away.tap) {
                guard.put(&away.tap, cut.number, &split::replaced(cut))?; // the same as before
                valve::knows_all(&away.tap)?;
                break;
            }
            if runs.get_or_insert_with(Instant::now).elapsed() > TO_APPEAR {
                note!("the original's tap is not here any more: it may run on another worker");
                break;
            }
        }
        thread::sleep(Duration::from_micros(200));
    }
    starts.join().expect("no panic")
}

/// Virtax starts a machine wherever there is most room. The valve is here, and whoever
/// replaces this one the next time looks for it here: so it goes back, before anybody new
/// is sent to it.
fn comes_back(machine: &str, worker: &str) {
    let often = Duration::from_millis(500);
    if let Err(error) = vx::until(TO_COME_BACK, often, || vx::go(machine, worker)) {
        note!("the original has started on another worker, and does not come back: {error:#}");
    }
}

/// Gives it what is new.
fn gives(machine: &str, new: &str) -> Result<String> {
    answers(machine)?;
    vx::inside(machine, new)?;
    // It is not done again once that is in the journal, and until then only the machine's
    // memory may have it.
    vx::inside(machine, "sync").context("writing it to the disk")
}

/// What was done in it has failed, and that may be because it stops. Waits until it can be seen
/// that it has, though not for long.
fn ends(machine: &str) {
    let _ = vx::until(TO_END, Duration::from_millis(200), || {
        ensure!(!vx::runs(machine)?, "it runs");
        Ok(())
    });
}

/// Waits until one can do something in it, but not if it does not run.
fn answers(machine: &str) -> Result<()> {
    let begun = Instant::now();
    while let Err(error) = vx::soon(machine, "true") {
        let is_stopped = vx::runs(machine).is_ok_and(|runs| !runs);
        ensure!(!is_stopped && begun.elapsed() < TO_ANSWER, error);
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

fn is_ready(cut: &Cut, next: &Next) -> bool {
    let ready = next.ready.as_ref();
    ready.is_none_or(|ready| vx::soon(&cut.machine, ready).is_ok())
}

/// Some of them by name.
pub fn names<'a>(all: impl IntoIterator<Item = &'a Flow>) -> String {
    let mut all: Vec<_> = all.into_iter().map(|flow| flow.peer).collect();
    all.sort_unstable();
    let more = all.len().saturating_sub(TO_NAME);
    let some: Vec<String> = all.iter().take(TO_NAME).map(ToString::to_string).collect();
    let mut some = some.join(", ");
    if more > 0 {
        let _ = write!(some, " and {more} more");
    }
    some
}

/// One of this machine's that somebody has begun, and that may go on. If the machine serves
/// with what the last one has brought there is nothing to go on with: those who were there
/// before that may stay with their copy, and this one is replaced once more.
fn begun(order: &Order, clock: &Clock) -> Result<Option<u32>> {
    let machine = vx::id(&order.machine)?;
    let begun = Instant::now();
    let mut all = loop {
        let all = cut::of(&machine);
        // It serves, and whoever stays with it is about to say so at the edge. Or the last of
        // those with the copy has gone just now, and what there was for them goes as well.
        let last = all.last().map(|cut| &cut.work.split);
        let next = last.and_then(|away| away.next.as_deref());
        let is_soon = next.is_some_and(Next::is_news) || last.is_some_and(|away| away.cleared);
        if !is_soon || begun.elapsed() > TO_BE_KNOWN {
            break all;
        }
        thread::sleep(Duration::from_millis(200));
    };
    let Some(cut) = all.last() else {
        return Ok(None);
    };
    let number = cut.number;
    let away = &cut.work.split;
    ensure!(
        split::stands(cut)?,
        "cut {number} of this machine is not settled yet, and that is tried again until it is: \
         `cleave settle {number}` says what is in the way"
    );
    if away
        .next
        .as_deref()
        .is_some_and(|next| next.serves() && !next.is_news())
    {
        for one in &all {
            clock.say(format_args!(
                "who came before the last time is still with the copy of cut {}, and stays there",
                one.number
            ));
        }
        return Ok(None);
    }
    let cut = all.pop().expect("it is there");
    let away = &cut.work.split;
    if away.next.is_some() && !away.drains {
        ensure!(
            !split::is_lost(&cut, away),
            "the copy of cut {number} is gone, and there is nothing to go on with: `cleave drain \
             {number}` ends it, and then this can begin anew"
        );
    }
    let changed = Cut::change(number, |cut| {
        let away = &mut cut.work.split;
        ensure!(!away.drains, "cut {number} of this machine ends just now");
        let next = away.next.as_deref_mut().with_context(|| {
            format!("the machine is divided, and a copy has a part of its clients: `cleave drain {number}`")
        })?;
        match &next.stage {
            Stage::Waits(_) | Stage::Started(None) => {}
            _ => bail!("somebody is at it: `cleave settle {number}` says how far it is"),
        }
        // Everybody has left, and nobody has come to one that has not served since.
        let stage = match &next.stage {
            Stage::Started(None) => Stage::New,
            _ => Stage::Leaves,
        };
        let afresh = next.afresh;
        *next = Next::of(order);
        (next.stage, next.afresh) = (stage, afresh);
        away.beside.retain(|port| !order.without.contains(port));
        Ok(())
    });
    changed?.context("somebody else has ended it")?;
    Ok(Some(number))
}

pub fn replace(order: &Order) -> Result<()> {
    let clock = Clock::start();
    let number = match begun(order, &clock)? {
        Some(number) => {
            clock.say(format_args!("cut {number} goes on where it was"));
            number
        }
        None => split::divide(
            &split::Order::to_replace(order)?,
            Some(Next::of(order)),
            &clock,
        )?,
    };
    follow(number, &clock, Duration::from_secs(order.within))
}

/// What is to be said as well if there was no room for the copy anywhere else.
fn only_its_worker(away: &Away) -> &'static str {
    match away.stays {
        Some(_) => ", only its worker, on which the copy still is",
        None => "",
    }
}

/// Says how far it is until the original serves again, or it goes no further.
fn follow(number: u32, clock: &Clock, patience: Duration) -> Result<()> {
    let mut before = None;
    let mut unseen = String::new();
    let mut looked = None::<Instant>;
    let mut started = None::<Instant>;
    loop {
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            split::look_after(number)?;
            looked = Some(Instant::now());
        }
        let cut = Cut::read(number)?.context("somebody else has ended it")?;
        let away = &cut.work.split;
        let next = away.next.as_deref().context("another cut has its number")?;
        ensure!(!away.drains || next.serves(), "somebody else ends it");
        if before.as_ref() != Some(&next.stage) && !next.is_news() {
            match &next.stage {
                Stage::Leaves => {}
                Stage::Stops if next.is_first() => clock.say(format_args!(
                    "nobody needs the original any more{}, and the copy goes on with what it was \
                     doing: it starts afresh before it is given what is new",
                    only_its_worker(away)
                )),
                Stage::Starts if next.is_first() => {}
                Stage::New if matches!(before, Some(Stage::Stops | Stage::Starts)) => {
                    clock.say("it has started afresh")
                }
                Stage::New => clock.say(format_args!(
                    "nobody needs the original any more{}",
                    only_its_worker(away)
                )),
                Stage::Stops => clock.say("it is told to stop"),
                Stage::Starts => clock.say("it has stopped, and is started again"),
                Stage::Started(None) => clock.say("it runs, and is waited for"),
                Stage::Started(Some(_)) => {
                    clock.say("it serves: whoever comes from now on goes to it");
                    say!(
                        "those who were there before stay with the copy, which is removed when they \
                         have gone; `cleave drain {number} --within SECONDS` does not wait longer"
                    );
                    return Ok(());
                }
                Stage::Waits(why) if split::is_lost(&cut, away) => {
                    return Err(anyhow!(
                        "{why}. Whoever comes goes to the original: `cleave drain {number}` ends \
                         this, and then the same command can begin anew"
                    ));
                }
                Stage::Waits(why) => {
                    return Err(anyhow!(
                        "{why}. Everybody is served by the copy, and whoever comes too: the same \
                         command again goes on from here, and `cleave drain {number}` gives it up"
                    ));
                }
            }
            if !next.unseen.is_empty() && next.unseen != unseen {
                note!(
                    "but these have been led to the copy, and have said nothing since, though they \
                     were asked to: that they come there is not proved: {}",
                    next.unseen
                );
                unseen.clone_from(&next.unseen);
            }
            before = Some(next.stage.clone());
        }
        if matches!(next.stage, Stage::Started(_))
            && started.get_or_insert_with(Instant::now).elapsed() >= patience
        {
            ensure!(
                !next.serves(),
                "it serves, but the edge does not hear of it after {} s. Everybody is served by the \
                 copy, and whoever comes too, until it does: `cleave settle {number}` says how far \
                 it is",
                patience.as_secs()
            );
            ensure!(
                !split::is_lost(&cut, away),
                "nobody serves there after {} s, and the copy is gone, and who was there with it: \
                 put it right in the machine, and `cleave drain {number}` ends this",
                patience.as_secs()
            );
            bail!(
                "nobody serves there after {} s. Everybody is served by the copy, and whoever comes \
                 too, until somebody does: put it right in the machine, or the same command again \
                 with something else that is new. What has been written on its disk stays there",
                patience.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(100));
    }
}
