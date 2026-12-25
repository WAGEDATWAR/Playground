//! Playground's calendar (Blueprint §6.1): what the kernel's ticks add up to in a town.
//!
//! The kernel's clock knows only ticks. A game minute is [`TICKS_PER_GAME_MINUTE`] ticks and a game day is
//! [`TICKS_PER_DAY`] ticks. The runtime decides how fast ticks arrive in real time; nothing here
//! reads a clock.
//!
//! **Boundary convention.** A step processes the inputs stamped with the current tick `T`, then
//! advances the clock to `T + 1`, then computes [`TimeFlags`] *for the tick just entered*. So the first
//! minute boundary is seen when the clock reaches tick 10, and the first day boundary at tick 14,400.

use crate::world::{Playground, WorldState};
use ob_kernel::calendar::{Boundary, Calendar};
pub use ob_kernel::tick::{Clock, ClockOverflow};
use std::fmt;

pub const TICKS_PER_GAME_MINUTE: u64 = 10;
pub const MINUTES_PER_DAY: u64 = 1_440;
pub const TICKS_PER_DAY: u64 = TICKS_PER_GAME_MINUTE * MINUTES_PER_DAY;
pub const DEFAULT_SLOT_MINUTES: u32 = 30;

/// A game minute began.
pub const MINUTE: Boundary = Boundary::new("minute");
/// A schedule slot began. How long one is, is a world setting ([`SlotMinutes`]).
pub const SLOT: Boundary = Boundary::new("slot");
/// A day began, at midnight.
pub const DAY: Boundary = Boundary::new("day");

/// A rejected slot length.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BadSlotMinutes(pub u32);

impl fmt::Display for BadSlotMinutes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "slot length {} min must be 1..=1440 and divide 1440 evenly",
            self.0
        )
    }
}

impl std::error::Error for BadSlotMinutes {}

/// The schedule slot length in game minutes. Always divides a day evenly, so slot boundaries
/// always coincide with minute and day boundaries.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotMinutes(u32);

impl SlotMinutes {
    pub const DEFAULT: SlotMinutes = SlotMinutes(DEFAULT_SLOT_MINUTES);

    pub const fn new(minutes: u32) -> Result<SlotMinutes, BadSlotMinutes> {
        if minutes >= 1
            && minutes <= MINUTES_PER_DAY as u32
            && (MINUTES_PER_DAY as u32).is_multiple_of(minutes)
        {
            Ok(SlotMinutes(minutes))
        } else {
            Err(BadSlotMinutes(minutes))
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    /// Ticks per slot.
    pub const fn ticks(self) -> u64 {
        self.0 as u64 * TICKS_PER_GAME_MINUTE
    }

    pub const fn slots_per_day(self) -> u32 {
        (MINUTES_PER_DAY as u32) / self.0
    }
}

impl Default for SlotMinutes {
    fn default() -> Self {
        SlotMinutes::DEFAULT
    }
}

/// The date and time of day, read off the kernel's tick counter.
pub trait DayClock {
    /// Zero-based day index.
    fn day(self) -> u64;
    fn minute_of_day(self) -> u32;
    fn slot_of_day(self, slot: SlotMinutes) -> u32;
}

impl DayClock for Clock {
    fn day(self) -> u64 {
        self.tick() / TICKS_PER_DAY
    }

    fn minute_of_day(self) -> u32 {
        ((self.tick() % TICKS_PER_DAY) / TICKS_PER_GAME_MINUTE) as u32
    }

    fn slot_of_day(self, slot: SlotMinutes) -> u32 {
        ((self.tick() % TICKS_PER_DAY) / slot.ticks()) as u32
    }
}

/// Playground's calendar for one tick: the date, and which boundaries the tick crossed. `new_day` implies `slot`
/// implies `minute`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TimeFlags {
    /// The tick just entered.
    pub tick: u64,
    pub day: u64,
    pub minute_of_day: u32,
    pub slot_of_day: u32,
    pub minute: bool,
    pub slot: bool,
    pub new_day: bool,
}

impl Calendar<Playground> for TimeFlags {
    /// The names are what packs write as a system's `cadence` (`pg_api::CADENCES`).
    const BOUNDARIES: &'static [Boundary] = &[MINUTE, SLOT, DAY];
    /// Replay logs hold one state hash a day.
    const CHECKPOINT: Boundary = DAY;

    fn read(world: &WorldState) -> TimeFlags {
        flags_for(world.clock.tick(), world.game.settings.slot_minutes)
    }

    fn crossed(&self, boundary: Boundary) -> bool {
        match boundary {
            MINUTE => self.minute,
            SLOT => self.slot,
            DAY => self.new_day,
            _ => false,
        }
    }

    fn period(&self) -> u64 {
        self.day
    }
}

/// Flags for having just entered `tick`.
pub fn flags_for(tick: u64, slot: SlotMinutes) -> TimeFlags {
    let clock = Clock::from_tick(tick);
    TimeFlags {
        tick,
        day: clock.day(),
        minute_of_day: clock.minute_of_day(),
        slot_of_day: clock.slot_of_day(slot),
        minute: tick.is_multiple_of(TICKS_PER_GAME_MINUTE),
        slot: tick.is_multiple_of(slot.ticks()),
        new_day: tick.is_multiple_of(TICKS_PER_DAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn constants_match_the_spec() {
        assert_eq!(TICKS_PER_DAY, 14_400);
        assert_eq!(SlotMinutes::DEFAULT.ticks(), 300);
        assert_eq!(SlotMinutes::DEFAULT.slots_per_day(), 48);
    }

    #[test]
    fn slot_minutes_must_divide_the_day() {
        for ok in [
            1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 20, 24, 30, 45, 60, 90, 120, 180, 240, 360, 480, 720,
            1440,
        ] {
            assert!(SlotMinutes::new(ok).is_ok(), "{ok}");
        }
        for bad in [0, 7, 11, 25, 31, 100, 1439, 1441, 2880, u32::MAX] {
            assert_eq!(SlotMinutes::new(bad), Err(BadSlotMinutes(bad)), "{bad}");
        }
    }

    #[test]
    fn boundary_ticks_with_default_slots() {
        let s = SlotMinutes::DEFAULT;
        let f = |t| flags_for(t, s);
        assert!(!f(9).minute && f(10).minute);
        assert!(f(10).minute && !f(10).slot);
        assert!(!f(299).slot && f(300).slot && f(300).minute);
        assert!(!f(14_399).new_day && f(14_400).new_day);
        assert!(f(14_400).slot && f(14_400).minute);
        assert_eq!(f(14_400).day, 1);
        assert_eq!(f(14_399).day, 0);
    }

    #[test]
    fn systems_can_wait_for_each_boundary() {
        use ob_kernel::calendar::Cadence;
        let due = |boundary, tick| {
            Cadence::At(boundary).due::<Playground>(tick, &flags_for(tick, SlotMinutes::DEFAULT))
        };
        for (tick, expected) in [
            (9, [false, false, false]),
            (10, [true, false, false]),
            (300, [true, true, false]),
            (14_400, [true, true, true]),
        ] {
            assert_eq!([MINUTE, SLOT, DAY].map(|b| due(b, tick)), expected);
        }
    }

    /// Packs write the names, so the API table and the calendar must agree.
    #[test]
    fn packs_can_name_every_cadence() {
        use ob_kernel::calendar::Cadence;
        let mut ours = vec!["tick"];
        ours.extend(TimeFlags::BOUNDARIES.iter().map(|b| b.name()));
        assert_eq!(ours, pg_api::CADENCES);
        for name in pg_api::CADENCES {
            let cadence = Cadence::named::<Playground>(name).unwrap();
            assert_eq!(cadence.to_string(), *name);
        }
    }

    #[test]
    fn time_wraps_at_midnight() {
        let c = Clock::from_tick(TICKS_PER_DAY - 1);
        assert_eq!((c.day(), c.minute_of_day()), (0, 1439));
        let c = Clock::from_tick(TICKS_PER_DAY);
        assert_eq!(
            (
                c.day(),
                c.minute_of_day(),
                c.slot_of_day(SlotMinutes::DEFAULT)
            ),
            (1, 0, 0)
        );
        let c = Clock::from_tick(TICKS_PER_DAY * 3 + 300);
        assert_eq!(
            (
                c.day(),
                c.minute_of_day(),
                c.slot_of_day(SlotMinutes::DEFAULT)
            ),
            (3, 30, 1)
        );
    }

    #[test]
    fn slot_of_day_runs_zero_to_slots_per_day_minus_one() {
        let s = SlotMinutes::DEFAULT;
        assert_eq!(
            Clock::from_tick(TICKS_PER_DAY - 1).slot_of_day(s),
            s.slots_per_day() - 1
        );
    }

    proptest! {
        #[test]
        fn boundaries_nest(tick in 1u64..10_000_000, slot_idx in 0usize..8) {
            let slots = [1u32, 5, 10, 30, 60, 120, 480, 1440];
            let s = SlotMinutes::new(slots[slot_idx]).unwrap();
            let f = flags_for(tick, s);
            prop_assert!(!f.new_day || f.slot);
            prop_assert!(!f.slot || f.minute);
            prop_assert!(f.minute_of_day < 1440);
            prop_assert!(f.slot_of_day < s.slots_per_day());
        }

        #[test]
        fn exactly_one_new_day_per_day_of_ticks(start in 1u64..1_000_000) {
            let s = SlotMinutes::DEFAULT;
            let days = (start..start + TICKS_PER_DAY).filter(|&t| flags_for(t, s).new_day).count();
            prop_assert_eq!(days, 1);
        }
    }
}
