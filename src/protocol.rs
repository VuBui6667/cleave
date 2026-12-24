//! Who has the containers: what a half does when something happens.
//!
//! Neither half needs anybody outside to agree with the other:
//!
//! ```text
//!     copy                              original
//!      | hello ------------------------->|  the network carries both ways
//!      |<------------------------- hello |
//!      | arrived ----------------------->|  decides: moved. Writes it down,
//!      |                                 |  opens its end of the tunnel
//!      |<------------------------- yours |
//!      | wakes them                      |
//! ```
//!
//! The original decides, once. It writes the decision to its disk before
//! anybody hears of it. The copy wakes nobody before it hears `yours`; what is
//! said is said again until it is answered.
//!
//! A copy begins as the original in every bit, and waits, as the original does,
//! for the copy to come. It may not take itself for the original, however late
//! it wakes: only who can prove to be the original may go on by itself.
//!
//! No clock, file or socket is touched here, so the rules that run in the
//! halves are the very ones that the test below takes through everything that
//! can happen to them.

use std::fmt::{self, Display};
use std::net::Ipv4Addr;
use std::str::FromStr;

use anyhow::{Error, Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decision {
    Home,
    Moved(Ipv4Addr),
}

impl Display for Decision {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Home => write!(to, "home"),
            Self::Moved(address) => write!(to, "moved-{address}"),
        }
    }
}

impl FromStr for Decision {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        match text.strip_prefix("moved-") {
            Some(address) => Ok(Self::Moved(address.parse()?)),
            None if text == "home" => Ok(Self::Home),
            None => bail!("no decision: {text}"),
        }
    }
}

/// What one half says to the other.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Word {
    Hello,
    Arrived,
    /// The copy cannot take them, and why.
    No(String),
    Yours,
    Home,
}

impl Display for Word {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Hello => write!(to, "hello"),
            Self::Arrived => write!(to, "arrived"),
            Self::No(why) => write!(to, "no {why}"),
            Self::Yours => write!(to, "yours"),
            Self::Home => write!(to, "home"),
        }
    }
}

impl FromStr for Word {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        Ok(match text {
            "hello" => Self::Hello,
            "arrived" => Self::Arrived,
            "yours" => Self::Yours,
            "home" => Self::Home,
            _ => match text.strip_prefix("no ") {
                Some(why) => Self::No(why.to_owned()),
                None => bail!("no word: {text}"),
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Everything runs, or a half has started without knowing more.
    Whole,
    /// Everything stands still: the original until it has decided, and the copy
    /// until it has its address.
    Still {
        /// Somebody outside has said that this is the original.
        original: bool,
    },
    /// The original, afterwards.
    Decided(Decision),
    /// The copy, and what it says until it is answered.
    Asks(Word),
    /// The copy, with its containers.
    Awake,
    /// The copy, when they have gone on in the original.
    Sleeps,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Everything is to stand still.
    Begin,
    /// Somebody outside says that this is the original. Said once the copy is
    /// made, and only to the original.
    Original,
    /// They have stood still for long enough. `original`: the machine was
    /// never carried on since they stopped, so it is no copy.
    Late {
        original: bool,
    },
    /// Somebody outside gives up.
    GiveUp,
    /// The machine has another address: it is the copy. It has taken the
    /// containers' place in the network, or could not.
    Carried(Result<(), String>),
    Heard(Word, Ipv4Addr),
    /// This is written on the original's disk.
    Stands(Decision),
    /// Time to say again what has not been answered.
    Again,
    /// Somebody outside has read the decision in the original: the containers
    /// are the copy's.
    Wake,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Stop everything. Whoever cannot gives up.
    Stop,
    /// Write it down, for good, unless something is written. What is written
    /// then comes back as `Stands`.
    Decide(Decision),
    /// Everything goes on here.
    GoOn,
    /// Those that left are at the far end of a tunnel; the others go on.
    LetGo(Ipv4Addr),
    /// Those that left run here.
    Take,
    /// To the original, unless it is said to whom.
    Say(Word, Option<Ipv4Addr>),
}

impl Phase {
    /// How a half begins that finds this on its disk.
    pub fn begin(written: Option<Decision>) -> (Self, Vec<Act>) {
        let mut phase = Self::Whole;
        let acts = written.map(|stands| phase.on(Event::Stands(stands)));
        (phase, acts.unwrap_or_default())
    }

    pub fn on(&mut self, event: Event) -> Vec<Act> {
        match (&mut *self, event) {
            // The original.
            (Self::Whole, Event::Begin) => {
                *self = Self::Still { original: false };
                vec![Act::Stop]
            }
            (Self::Still { original }, Event::Original) => {
                *original = true;
                vec![]
            }
            (Self::Still { original: told }, Event::Late { original }) if *told || original => {
                vec![Act::Decide(Decision::Home)]
            }
            (Self::Whole | Self::Still { .. }, Event::GiveUp) => {
                vec![Act::Decide(Decision::Home)]
            }
            (Self::Still { .. }, Event::Heard(Word::Hello, from)) => {
                vec![Act::Say(Word::Hello, Some(from))]
            }
            (Self::Still { .. }, Event::Heard(Word::Arrived, from)) => {
                vec![Act::Decide(Decision::Moved(from))]
            }
            (Self::Still { .. }, Event::Heard(Word::No(_), _)) => {
                vec![Act::Decide(Decision::Home)]
            }
            (Self::Whole | Self::Still { .. }, Event::Stands(stands)) => {
                *self = Self::Decided(stands);
                match stands {
                    Decision::Home => vec![Act::GoOn],
                    Decision::Moved(to) => {
                        vec![Act::LetGo(to), Act::Say(Word::Yours, Some(to))]
                    }
                }
            }
            (Self::Decided(stands), Event::Heard(_, from)) => {
                let theirs = *stands == Decision::Moved(from);
                let word = if theirs { Word::Yours } else { Word::Home };
                vec![Act::Say(word, Some(from))]
            }
            // The copy.
            (Self::Still { .. }, Event::Carried(taken)) => {
                let word = taken.map_or_else(Word::No, |()| Word::Hello);
                *self = Self::Asks(word.clone());
                vec![Act::Say(word, None)]
            }
            (Self::Asks(word), Event::Again) => vec![Act::Say(word.clone(), None)],
            (Self::Asks(word @ Word::Hello), Event::Heard(Word::Hello, _)) => {
                *word = Word::Arrived;
                vec![Act::Say(Word::Arrived, None)]
            }
            (Self::Asks(Word::Arrived), Event::Heard(Word::Yours, _))
            // Whoever says so has read it. A half that has started anew in the
            // copy knows nothing.
            | (Self::Asks(_) | Self::Whole, Event::Wake) => {
                *self = Self::Awake;
                vec![Act::Take]
            }
            (Self::Asks(_), Event::Heard(Word::Home, _)) => {
                *self = Self::Sleeps;
                vec![]
            }
            _ => vec![],
        }
    }
}

/// Everything that can happen, one after the other, in every order.
#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

    use super::*;

    const ORIGINAL: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
    const COPY: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 2);

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct Machine {
        /// None: the half has died, and starts again when it is spoken to.
        half: Option<Phase>,
        disk: Option<Decision>,
        /// Whether those that leave run here.
        runs: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Tool {
        Begins,
        Stopped,
        Captured,
        /// Whether the original was told that it is the original, and whether
        /// the copy was made; the one does not wait for the other.
        Makes {
            told: bool,
            made: bool,
        },
        /// Knows what stands, and carries it out.
        Knows(Decision),
        /// Dead. Somebody comes after it, or not.
        Dead,
        Done,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct World {
        original: Machine,
        point: Option<Machine>,
        copy: Option<Machine>,
        /// All that was ever said, and to whom. It may arrive at any time, any
        /// number of times, or never.
        said: BTreeSet<(Word, Ipv4Addr)>,
        tool: Tool,
        /// Where the tool died: its last order may still arrive, at any time.
        late: Option<Tool>,
        /// Whether a half or a machine has died.
        crashed: bool,
    }

    /// What must not be done, done: the test has to find out.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Mistake {
        None,
        /// A copy that wakes late goes by its clock alone.
        LateWithoutProof,
        /// The decision is told before it is safe on the disk.
        SaidBeforeWritten,
        /// The point was taken when the original had already gone on.
        CaptureTooLate,
        /// The original is told so before the copy is taken.
        ToldTooEarly,
        /// The copy wakes them as soon as it hears the original.
        WakesAtHello,
    }

    impl Machine {
        fn does(&mut self, own: Ipv4Addr, event: Event, said: &mut BTreeSet<(Word, Ipv4Addr)>) {
            let Some(half) = &mut self.half else { return };
            let acts = half.on(event);
            self.act(own, acts, said);
        }

        fn act(&mut self, own: Ipv4Addr, acts: Vec<Act>, said: &mut BTreeSet<(Word, Ipv4Addr)>) {
            for act in acts {
                match act {
                    Act::Decide(choice) => {
                        let stands = *self.disk.get_or_insert(choice);
                        self.does(own, Event::Stands(stands), said);
                    }
                    Act::Stop => self.runs = false,
                    Act::GoOn | Act::Take => self.runs = true,
                    Act::LetGo(_) => {}
                    Act::Say(word, to) => {
                        said.insert((word, to.unwrap_or(ORIGINAL)));
                    }
                }
            }
        }

        /// An order from outside starts a half that has died.
        fn ordered(&mut self, own: Ipv4Addr, event: Event, said: &mut BTreeSet<(Word, Ipv4Addr)>) {
            if self.half.is_none() {
                let (half, acts) = Phase::begin(self.disk);
                self.half = Some(half);
                self.act(own, acts, said);
            }
            self.does(own, event, said);
        }
    }

    impl World {
        fn new() -> Self {
            Self {
                original: Machine {
                    half: Some(Phase::Whole),
                    disk: None,
                    runs: true,
                },
                point: None,
                copy: None,
                said: BTreeSet::new(),
                tool: Tool::Begins,
                late: None,
                crashed: false,
            }
        }

        fn change(&self, change: impl FnOnce(&mut Self)) -> Self {
            let mut next = self.clone();
            change(&mut next);
            next
        }

        /// What the halves do without anybody outside.
        fn alone(&self, mistake: Mistake) -> Vec<Self> {
            let mut next = vec![];
            if matches!(self.original.half, Some(Phase::Still { .. })) {
                next.push(self.change(|w| {
                    w.original
                        .does(ORIGINAL, Event::Late { original: true }, &mut w.said);
                }));
            }
            for (word, to) in &self.said {
                next.push(self.change(|w| {
                    let word = word.clone();
                    if *to == ORIGINAL {
                        w.original
                            .does(ORIGINAL, Event::Heard(word, COPY), &mut w.said);
                    } else if let Some(copy) = &mut w.copy {
                        if mistake == Mistake::WakesAtHello && word == Word::Hello {
                            copy.does(COPY, Event::Wake, &mut w.said);
                        }
                        copy.does(COPY, Event::Heard(word, ORIGINAL), &mut w.said);
                    }
                }));
            }
            if let Some(copy) = &self.copy {
                let late = Event::Late {
                    original: mistake == Mistake::LateWithoutProof,
                };
                let mut events = vec![Event::Again];
                if matches!(copy.half, Some(Phase::Still { .. })) {
                    let carried = [Ok(()), Err("why".to_owned())];
                    events.extend(carried.map(Event::Carried));
                    events.push(late);
                }
                for event in events {
                    next.push(self.change(|w| {
                        let copy = w.copy.as_mut().expect("it is there");
                        copy.does(COPY, event, &mut w.said);
                    }));
                }
            }
            next
        }

        /// What somebody outside does: off.rs in short.
        fn outside(&self, mistake: Mistake) -> Vec<Self> {
            let mut next = vec![];
            let mut then = |tool, change: &dyn Fn(&mut Self)| {
                next.push(self.change(|w| {
                    w.tool = tool;
                    change(w);
                }));
            };
            let wake = |w: &mut Self| {
                if let Some(copy) = &mut w.copy {
                    copy.ordered(COPY, Event::Wake, &mut w.said);
                }
            };
            match self.tool {
                Tool::Begins => then(Tool::Stopped, &|w| {
                    w.original.ordered(ORIGINAL, Event::Begin, &mut w.said);
                    if mistake == Mistake::ToldTooEarly {
                        w.original.does(ORIGINAL, Event::Original, &mut w.said);
                    }
                }),
                Tool::Stopped => {
                    // The tool knows from its clock whether the original can
                    // have gone on by itself, and then throws the point away.
                    let decided = self.original.disk.is_some();
                    if !decided || mistake == Mistake::CaptureTooLate {
                        then(Tool::Captured, &|w| w.point = Some(w.original.clone()));
                    }
                }
                Tool::Captured => then(
                    Tool::Makes {
                        told: false,
                        made: false,
                    },
                    &|_| {},
                ),
                Tool::Makes { told, made } => {
                    if !told {
                        then(Tool::Makes { told: true, made }, &|w| {
                            w.original.ordered(ORIGINAL, Event::Original, &mut w.said);
                        });
                    }
                    if !made {
                        then(Tool::Makes { told, made: true }, &|w| {
                            w.copy = w.point.take()
                        });
                    }
                    if let Some(Phase::Decided(stands)) = self.original.half
                        && made
                    {
                        then(Tool::Knows(stands), &|_| {});
                    }
                }
                Tool::Dead => {
                    let mut w = self.clone();
                    w.original.ordered(ORIGINAL, Event::GiveUp, &mut w.said);
                    let stands = w.original.disk.expect("it has been asked to decide");
                    w.tool = Tool::Knows(stands);
                    next.push(w);
                }
                Tool::Knows(Decision::Home) => {
                    then(Tool::Done, &|w| (w.copy, w.point) = (None, None))
                }
                Tool::Knows(Decision::Moved(_)) => then(Tool::Done, &wake),
                Tool::Done => {}
            }
            if let Some(late) = self.late {
                let order = self.change(|w| (w.tool, w.late) = (late, None));
                next.extend(order.outside(mistake).into_iter().map(|mut w| {
                    w.tool = self.tool;
                    w
                }));
            }
            next
        }

        fn faults(&self, mistake: Mistake) -> Vec<Self> {
            let mut next = vec![];
            if !matches!(self.tool, Tool::Dead | Tool::Done) {
                next.push(self.change(|w| (w.tool, w.late) = (Tool::Dead, Some(w.tool))));
            }
            let mut dies = |change: &dyn Fn(&mut Self)| {
                next.push(self.change(|w| {
                    w.crashed = true;
                    change(w);
                }));
            };
            dies(&|w| w.original.half = None);
            dies(&|w| {
                (w.original.half, w.original.runs) = (None, false);
                if mistake == Mistake::SaidBeforeWritten {
                    w.original.disk = None;
                }
            });
            if self.copy.is_some() {
                dies(&|w| w.copy.as_mut().expect("it is there").half = None);
                dies(&|w| {
                    let copy = w.copy.as_mut().expect("it is there");
                    (copy.half, copy.runs) = (None, false);
                });
            }
            next
        }

        fn runs(&self) -> (bool, bool) {
            (
                self.original.runs,
                self.copy.as_ref().is_some_and(|copy| copy.runs),
            )
        }

        fn wrong(&self) -> Option<&'static str> {
            let (original, copy) = self.runs();
            let moved = matches!(self.original.disk, Some(Decision::Moved(_)));
            match () {
                () if original && copy => Some("they run in both halves"),
                () if copy && !moved => Some("they run in the copy, and nobody has decided so"),
                () if original && moved => Some("they run in the original, which has let them go"),
                () if self.tool == Tool::Done && !self.crashed && original == copy => {
                    Some("it is over, and they run nowhere")
                }
                () => None,
            }
        }
    }

    /// Goes to every world that can be reached. Gives the way to the first that
    /// is wrong, or all of them.
    fn explore(mistake: Mistake) -> Result<HashSet<World>, String> {
        let begin = World::new();
        let mut from: HashMap<World, Option<World>> = HashMap::from([(begin.clone(), None)]);
        let mut ahead = VecDeque::from([begin]);
        while let Some(world) = ahead.pop_front() {
            if let Some(wrong) = world.wrong() {
                let mut way = vec![format!("{wrong}: {world:#?}")];
                let mut at = &world;
                while let Some(Some(before)) = from.get(at) {
                    way.push(format!("{before:?}"));
                    at = before;
                }
                way.reverse();
                return Err(way.join("\n"));
            }
            let steps = [
                world.alone(mistake),
                world.outside(mistake),
                world.faults(mistake),
            ];
            for next in steps.into_iter().flatten() {
                if !from.contains_key(&next) {
                    from.insert(next.clone(), Some(world.clone()));
                    ahead.push_back(next);
                }
            }
        }
        Ok(from.into_keys().collect())
    }

    /// Whether there is a way, by these steps, to a world that is well.
    fn ends_well(
        world: &World,
        steps: impl Fn(&World) -> Vec<World>,
        well: impl Fn(&World) -> bool,
    ) -> bool {
        let mut known = HashSet::from([world.clone()]);
        let mut ahead = vec![world.clone()];
        while let Some(world) = ahead.pop() {
            if well(&world) {
                return true;
            }
            for next in steps(&world) {
                if known.insert(next.clone()) {
                    ahead.push(next);
                }
            }
        }
        false
    }

    #[test]
    fn whatever_happens_they_run_in_one_half() {
        let worlds = explore(Mistake::None).unwrap_or_else(|way| panic!("{way}"));
        println!("{} worlds", worlds.len());
        assert!(worlds.iter().any(|world| world.runs() == (false, true)));
    }

    #[test]
    fn whoever_comes_after_can_end_it() {
        let once = |world: &World| world.runs().0 != world.runs().1;
        for world in explore(Mistake::None).expect("no world is wrong") {
            let steps = |world: &World| {
                let mut steps = world.alone(Mistake::None);
                steps.extend(world.outside(Mistake::None));
                steps.push(world.change(|w| w.tool = Tool::Dead)); // and settles
                steps
            };
            let well = |world: &World| world.tool == Tool::Done && once(world);
            assert!(ends_well(&world, steps, well), "no way out of {world:#?}");
        }
    }

    #[test]
    fn the_halves_do_without_anybody() {
        for world in explore(Mistake::None).expect("no world is wrong") {
            if world.crashed || world.tool == Tool::Done {
                continue;
            }
            let steps = |world: &World| world.alone(Mistake::None);
            let well = |world: &World| world.runs().0 != world.runs().1;
            assert!(ends_well(&world, steps, well), "no way out of {world:#?}");
        }
    }

    #[test]
    fn every_mistake_is_found() {
        for mistake in [
            Mistake::LateWithoutProof,
            Mistake::SaidBeforeWritten,
            Mistake::CaptureTooLate,
            Mistake::ToldTooEarly,
            Mistake::WakesAtHello,
        ] {
            assert!(explore(mistake).is_err(), "{mistake:?} goes unnoticed");
        }
    }

    #[test]
    fn words_and_decisions_are_read_as_written() {
        let no = Word::No("a container has come".into());
        for word in [Word::Hello, Word::Arrived, no, Word::Yours, Word::Home] {
            assert_eq!(word.to_string().parse::<Word>().unwrap(), word);
        }
        for decision in [Decision::Home, Decision::Moved(COPY)] {
            assert_eq!(decision.to_string().parse::<Decision>().unwrap(), decision);
        }
    }
}
