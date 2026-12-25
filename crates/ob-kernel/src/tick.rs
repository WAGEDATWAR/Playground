//! The simulation clock (Blueprint §6.1): the kernel counts ticks and knows nothing else about time.
//!
//! What a tick means (minutes, days, turns) belongs to the game. Playground reads its minutes, slots and days
//! off this clock in `pg_core::time`; boundary flags become a `Calendar` trait in Oberon step X6.

use crate::canon::{Canon, ToCanon};
use std::fmt;

/// The tick counter overflowed `u64` (unreachable in practice; reported rather than wrapped).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ClockOverflow;

impl fmt::Display for ClockOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("simulation clock overflowed")
    }
}

impl std::error::Error for ClockOverflow {}

/// The only time source of a simulation (`World.clock`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    tick: u64,
}

impl Clock {
    pub const fn new() -> Clock {
        Clock { tick: 0 }
    }

    pub const fn from_tick(tick: u64) -> Clock {
        Clock { tick }
    }

    pub const fn tick(self) -> u64 {
        self.tick
    }

    pub fn advance(&mut self) -> Result<(), ClockOverflow> {
        self.tick = self.tick.checked_add(1).ok_or(ClockOverflow)?;
        Ok(())
    }
}

impl ToCanon for Clock {
    fn to_canon(&self) -> Canon {
        Canon::map([("tick", self.tick.to_canon())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_counts_and_reports_overflow() {
        let mut c = Clock::new();
        c.advance().unwrap();
        c.advance().unwrap();
        assert_eq!(c.tick(), 2);
        let mut max = Clock::from_tick(u64::MAX);
        assert_eq!(max.advance(), Err(ClockOverflow));
        assert_eq!(
            max.tick(),
            u64::MAX,
            "failed advance must not change the clock"
        );
    }
}
