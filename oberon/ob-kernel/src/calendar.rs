//! What a tick means in time (Oberon step X6, D-107, ED-022).
//!
//! The kernel counts ticks and nothing else. A game says what they add up to by implementing [`Calendar`]: it
//! names its [`Boundary`]s (Playground: minute, slot and day; another game: a season, a turn, a wave) and says
//! which of them each tick crosses. A system's [`Cadence`] is then either a number of ticks or one of those
//! names, and the kernel needs to know no more than that.
//!
//! **Convention.** A step applies the inputs of tick `T`, advances the clock to `T + 1`, and then asks about the
//! tick *just entered*. Tick 0 is never entered, so nothing is due on it.

use crate::game::Game;
use crate::world::World;
use std::fmt;
use std::num::NonZeroU64;

/// A named moment of a game's calendar, such as the start of a day.
///
/// Packs and replay logs use the name, so for a released game it is part of both formats.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Boundary(&'static str);

impl Boundary {
    pub const fn new(name: &'static str) -> Boundary {
        Boundary(name)
    }

    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// The calendar of a game. A value of the type is what the calendar says about one tick; systems read it as
/// `ctx.flags`, so it can carry whatever they often need (the number of the day, the time of day).
pub trait Calendar<G: Game>: Copy + fmt::Debug + PartialEq + Eq + Send + 'static {
    /// Every boundary of the calendar. A system can only wait for one that is listed here.
    const BOUNDARIES: &'static [Boundary];

    /// The boundary at which the state hash is recorded, one of [`Calendar::BOUNDARIES`]. It is the grain at
    /// which a replay is checked, and replay logs are written in its name (`day_hashes`).
    const CHECKPOINT: Boundary;

    /// Reads the calendar for the tick `world`'s clock has just entered. It must depend on nothing but the
    /// world, or a restored run would differ from the original.
    fn read(world: &World<G>) -> Self;

    /// Whether this tick crossed `boundary`.
    fn crossed(&self, boundary: Boundary) -> bool;

    /// The number of the period between two checkpoints that this tick is in (Playground: the day).
    fn period(&self) -> u64;
}

/// How often a system runs.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Cadence {
    /// On every tick whose number is a multiple of this. It is worked out from the tick, not counted, so there
    /// is nothing to save.
    Every(NonZeroU64),
    /// On every tick that crosses this boundary of the game's calendar.
    At(Boundary),
}

impl Cadence {
    /// Every tick.
    pub const TICK: Cadence = Cadence::Every(NonZeroU64::MIN);

    /// The cadence a pack or a tool means by `name`: `tick`, or a boundary of the game's calendar.
    pub fn named<G: Game>(name: &str) -> Option<Cadence> {
        if name == TICK_NAME {
            return Some(Cadence::TICK);
        }
        let mut all = G::Calendar::BOUNDARIES.iter().copied();
        all.find(|b| b.name() == name).map(Cadence::At)
    }

    /// Whether a system with this cadence runs on `tick`, which the calendar describes as `now`.
    pub fn due<G: Game>(self, tick: u64, now: &G::Calendar) -> bool {
        match self {
            Cadence::Every(n) => tick.is_multiple_of(n.get()),
            Cadence::At(boundary) => now.crossed(boundary),
        }
    }

    /// The boundary this waits for, if the calendar of `G` does not have it: such a system would never run.
    pub(crate) fn unknown_boundary<G: Game>(self) -> Option<Boundary> {
        match self {
            Cadence::At(b) if !G::Calendar::BOUNDARIES.contains(&b) => Some(b),
            _ => None,
        }
    }
}

const TICK_NAME: &str = "tick";

/// Names no boundary may have: `tick` is a cadence of its own, and the others are keys beside the checkpoint's
/// name in a replay log.
pub(crate) const RESERVED_NAMES: [&str; 3] = [TICK_NAME, "hash", "tables"];

impl fmt::Display for Cadence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad`, so that tools can line the names up in a table.
        match self {
            Cadence::Every(n) if n.get() == 1 => f.pad(TICK_NAME),
            Cadence::Every(n) => f.pad(&format!("{n} ticks")),
            Cadence::At(boundary) => f.pad(boundary.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toy::{Ponds, Tide, HIGH_TIDE};

    fn every(n: u64) -> Cadence {
        Cadence::Every(NonZeroU64::new(n).unwrap())
    }

    #[test]
    fn a_cadence_is_a_number_of_ticks_or_a_boundary() {
        let due = |c: Cadence| -> Vec<u64> {
            (1..=20).filter(|t| c.due::<Ponds>(*t, &Tide(*t))).collect()
        };
        assert_eq!(due(Cadence::TICK).len(), 20);
        assert_eq!(due(every(7)), [7, 14]);
        assert_eq!(due(Cadence::At(HIGH_TIDE)), [10, 20]);
        assert!(due(Cadence::At(Boundary::new("dawn"))).is_empty());
    }

    #[test]
    fn cadences_have_names() {
        let named = Cadence::named::<Ponds>;
        assert_eq!(named("tick"), Some(Cadence::TICK));
        assert_eq!(named("high_tide"), Some(Cadence::At(HIGH_TIDE)));
        assert_eq!(named("day"), None, "this game has no days");
        for c in [Cadence::TICK, Cadence::At(HIGH_TIDE)] {
            assert_eq!(named(&c.to_string()), Some(c));
        }
        assert_eq!(every(5).to_string(), "5 ticks");
        assert_eq!(format!("{:<6}|", Cadence::TICK), "tick  |");
    }
}
