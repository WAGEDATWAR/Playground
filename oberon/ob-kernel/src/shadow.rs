//! Shadow verification (suggestion S-030, Blueprint §6.4): the span between two keyframes is simulated again in
//! a **fresh** sim (another thread count, a newly built pipeline, new script VMs) and compared with what the
//! first run recorded. A mismatch means the simulation depended on something other than its inputs.
//!
//! How sims are built, when keyframes are taken and on which thread the check runs belong to the runtime.

use crate::game::Game;
use crate::hash::StateHash;
use crate::input::StampedInput;
use crate::sim::{Sim, SimSnapshot};

/// A full snapshot at a tick, with what is needed to verify and replay from it.
#[derive(Clone)]
pub struct Keyframe<G: Game> {
    pub tick: u64,
    pub snapshot: SimSnapshot<G>,
    pub hash: StateHash,
    pub tables: Vec<(&'static str, StateHash)>,
    /// How many inputs the session's input log held when this was taken.
    pub log_len: usize,
}

impl<G: Game> Keyframe<G> {
    pub fn capture(sim: &Sim<G>, log_len: usize) -> Keyframe<G> {
        let w = sim.world();
        Keyframe {
            tick: w.clock.tick(),
            snapshot: sim.snapshot(),
            hash: w.state_hash(),
            tables: w.table_hashes(),
            log_len,
        }
    }

    /// The inputs to resubmit when replaying from here up to `until_tick`: those logged since this keyframe
    /// that were not already queued in its snapshot (their sequence numbers are at or past the snapshot's).
    pub fn inputs_since<'a>(
        &self,
        log: &'a [StampedInput<G>],
        until_tick: u64,
    ) -> impl Iterator<Item = &'a StampedInput<G>> {
        let next_seq = self.snapshot.next_seq;
        log.get(self.log_len..)
            .unwrap_or(&[])
            .iter()
            .filter(move |s| s.seq >= next_seq && s.tick < until_tick)
    }
}

/// The result of simulating a span again in a fresh sim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShadowOutcome {
    Match {
        ticks: u64,
    },
    Mismatch {
        at_tick: u64,
        expected: StateHash,
        actual: StateHash,
        /// Tables whose hashes differ.
        tables: Vec<String>,
    },
    /// The span could not be replayed (a logged input was refused).
    Failed(String),
}

/// Simulates `from -> to` again, in the sim that `restore` builds from `from`'s snapshot, and compares with
/// `to`'s recorded hashes.
pub fn verify_span<G: Game>(
    restore: impl FnOnce(SimSnapshot<G>) -> Sim<G>,
    from: &Keyframe<G>,
    log: &[StampedInput<G>],
    to: &Keyframe<G>,
) -> ShadowOutcome {
    let ticks = to.tick.saturating_sub(from.tick);
    let mut sim = restore(from.snapshot.clone());
    for s in from.inputs_since(log, to.tick) {
        if let Err(e) = sim.submit(s.tick, s.input.clone()) {
            return ShadowOutcome::Failed(e.to_string());
        }
    }
    if let Err(e) = sim.run_ticks(ticks) {
        return ShadowOutcome::Failed(e.to_string());
    }
    let w = sim.world();
    let actual = w.state_hash();
    if actual == to.hash {
        return ShadowOutcome::Match { ticks };
    }
    let tables = w
        .table_hashes()
        .iter()
        .zip(&to.tables)
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, _)| a.0.to_owned())
        .collect();
    ShadowOutcome::Mismatch {
        at_tick: to.tick,
        expected: to.hash,
        actual,
        tables,
    }
}
