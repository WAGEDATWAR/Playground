//! The simulation of a Playground town: the kernel's [`Sim`](ob_kernel::sim::Sim) (Blueprint §6.2) running
//! Playground's systems.

use crate::dev;
use crate::path::BatchExecutor;
use crate::pipeline::Pipeline;
use crate::world::{Playground, WorldState};
pub use ob_kernel::sim::Checkpoint;

pub type Sim = ob_kernel::sim::Sim<Playground>;
pub type SimSnapshot = ob_kernel::sim::SimSnapshot<Playground>;

/// What only a Playground simulation has.
pub trait TownSim {
    /// A sim whose pipeline has the dev scaffolding systems installed.
    fn with_dev_systems(world: WorldState) -> Self;

    /// Chooses how path batches are solved. Results never depend on this choice, only speed does.
    fn set_executor(&mut self, exec: Box<dyn BatchExecutor>);

    /// `(hits, misses)` of the path cache.
    fn path_cache_stats(&self) -> (u64, u64);
}

impl TownSim for Sim {
    fn with_dev_systems(world: WorldState) -> Sim {
        let mut pipeline = Pipeline::new();
        dev::install(&mut pipeline);
        Sim::new(world, pipeline)
    }

    fn set_executor(&mut self, exec: Box<dyn BatchExecutor>) {
        self.services_mut().exec = exec;
    }

    fn path_cache_stats(&self) -> (u64, u64) {
        self.services().paths.stats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::{EntityId, Kind};
    use crate::input::{Command, SettingChange, SimInput};
    use crate::time::TICKS_PER_DAY;
    use proptest::prelude::*;

    fn sim(seed: &str) -> Sim {
        Sim::with_dev_systems(WorldState::new("Test Town", seed))
    }

    fn nudge(amount: i32) -> SimInput {
        SimInput::Command {
            actor: None,
            cmd: Command::DevNudge { amount },
        }
    }

    fn run_days(s: &mut Sim, days: u64) {
        s.run_ticks(days * TICKS_PER_DAY).unwrap();
    }

    #[test]
    fn same_seed_same_hashes_different_seed_different_hashes() {
        let (mut a, mut b, mut c) = (sim("alpha"), sim("alpha"), sim("beta"));
        for s in [&mut a, &mut b, &mut c] {
            run_days(s, 3);
        }
        assert_eq!(a.checkpoints(), b.checkpoints());
        assert_eq!(a.world().state_hash(), b.world().state_hash());
        assert_ne!(a.world().state_hash(), c.world().state_hash());
    }

    #[test]
    fn one_hash_per_day_boundary_at_the_right_ticks() {
        let mut s = sim("alpha");
        run_days(&mut s, 3);
        let days: Vec<_> = s.checkpoints().iter().map(|d| (d.period, d.tick)).collect();
        assert_eq!(days, vec![(1, 14_400), (2, 28_800), (3, 43_200)]);
        // Consecutive days differ because the probe walks.
        assert_ne!(s.checkpoints()[0].hash, s.checkpoints()[1].hash);
    }

    #[test]
    fn systems_run_on_their_cadence() {
        let mut s = sim("alpha");
        run_days(&mut s, 1);
        assert_eq!(
            s.world().game.probe.minutes,
            1440,
            "one probe step per game minute"
        );
        assert_eq!(s.world().game.probe.days, 1, "one day boundary crossed");
    }

    #[test]
    fn inputs_apply_exactly_on_their_stamped_tick() {
        let mut s = sim("alpha");
        s.submit(5, nudge(1_000_000)).unwrap();
        s.run_ticks(5).unwrap(); // ticks 0..=4 processed; the input (tick 5) has not applied yet
        assert_eq!(s.world().game.probe.value, 0);
        let report = s.step().unwrap(); // processes tick 5
        assert_eq!(report.inputs_applied, 1);
        assert_eq!(s.world().game.probe.value, 1_000_000);
        assert_eq!(
            report.events.first().map(|e| e.kind.as_str()),
            Some("dev.nudged")
        );
        assert_eq!(s.applied_inputs().len(), 1);
        assert_eq!(s.applied_inputs()[0].tick, 5);
    }

    #[test]
    fn past_inputs_are_refused() {
        let mut s = sim("alpha");
        s.run_ticks(10).unwrap();
        assert!(s.submit(9, nudge(1)).is_err());
        assert!(s.submit(10, nudge(1)).is_ok());
    }

    #[test]
    fn slot_setting_changes_apply_and_invalid_ones_are_rejected_visibly() {
        let mut s = sim("alpha");
        s.submit_now(SimInput::SettingChange(SettingChange::SlotMinutes(60)))
            .unwrap();
        let r = s.step().unwrap();
        assert_eq!(s.world().game.settings.slot_minutes.get(), 60);
        assert_eq!(r.events[0].kind, "setting_changed");

        let before = s.world().game.settings.clone();
        s.submit_now(SimInput::SettingChange(SettingChange::SlotMinutes(7)))
            .unwrap();
        let r = s.step().unwrap();
        assert_eq!(
            s.world().game.settings,
            before,
            "an invalid value must not change anything"
        );
        assert_eq!(r.events[0].kind, "input_rejected");
    }

    #[test]
    fn a_slot_setting_change_moves_the_slot_boundaries() {
        let mut s = sim("alpha");
        s.set_trace(true);
        s.submit_now(SimInput::SettingChange(SettingChange::SlotMinutes(60)))
            .unwrap();
        s.run_ticks(1).unwrap();
        // Tick 300 is a 30-minute boundary but not a 60-minute one.
        let mut slot_ticks = Vec::new();
        for _ in 0..700 {
            let r = s.step().unwrap();
            if r.flags.slot {
                slot_ticks.push(r.tick);
            }
        }
        assert_eq!(slot_ticks, vec![600]);
    }

    #[test]
    fn trace_lists_the_systems_that_ran() {
        let mut s = sim("alpha");
        s.set_trace(true);
        let r = s.step().unwrap();
        assert!(r.ran.contains(&"Maintenance".to_owned()));
        assert!(
            !r.ran.contains(&"dev.probe".to_owned()),
            "not a minute boundary"
        );
        s.set_trace(false);
        assert!(s.step().unwrap().ran.is_empty());
    }

    #[test]
    fn the_day_hash_matches_the_world_hash_at_that_moment() {
        let mut s = sim("alpha");
        s.run_ticks(TICKS_PER_DAY - 1).unwrap();
        let report = s.step().unwrap();
        assert_eq!(report.checkpoint, Some(s.world().state_hash()));
    }

    #[test]
    fn snapshot_and_restore_continue_identically_including_pending_inputs() {
        let mut full = sim("gamma");
        full.submit(100, nudge(7)).unwrap();
        full.submit(20_000, nudge(-9)).unwrap();
        full.run_ticks(TICKS_PER_DAY * 2).unwrap();

        let mut first = sim("gamma");
        first.submit(100, nudge(7)).unwrap();
        first.submit(20_000, nudge(-9)).unwrap();
        first.run_ticks(5_000).unwrap(); // snapshot is taken with the tick-20000 input still pending
        let snap = first.snapshot();
        assert_eq!(snap.pending.len(), 1);
        let mut resumed = {
            let mut p = Pipeline::new();
            dev::install(&mut p);
            Sim::restore(snap, p)
        };
        resumed.run_ticks(TICKS_PER_DAY * 2 - 5_000).unwrap();
        assert_eq!(resumed.world().state_hash(), full.world().state_hash());
        assert_eq!(resumed.world(), full.world());
    }

    #[test]
    fn input_order_on_one_tick_does_not_depend_on_submission_order() {
        let a_id = Some(EntityId::new(Kind::Pawn, 1));
        let b_id = Some(EntityId::new(Kind::Pawn, 2));
        let mk = |actor, amount| SimInput::Command {
            actor,
            cmd: Command::DevNudge { amount },
        };
        let mut x = sim("delta");
        x.submit(3, mk(a_id, 5)).unwrap();
        x.submit(3, mk(b_id, 9)).unwrap();
        let mut y = sim("delta");
        y.submit(3, mk(b_id, 9)).unwrap();
        y.submit(3, mk(a_id, 5)).unwrap();
        x.run_ticks(10).unwrap();
        y.run_ticks(10).unwrap();
        // Applied order is by actor, so both runs applied (a, b) and logged the same actors in order.
        let actors = |s: &Sim| {
            s.applied_inputs()
                .iter()
                .map(|i| i.input.actor())
                .collect::<Vec<_>>()
        };
        assert_eq!(actors(&x), vec![a_id, b_id]);
        assert_eq!(actors(&y), vec![a_id, b_id]);
        assert_eq!(x.world().state_hash(), y.world().state_hash());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn splitting_a_run_anywhere_gives_the_same_result(
            seed in "[a-z]{1,6}",
            split in 1u64..19_000,
            inputs in proptest::collection::vec((0u64..30_000, -1000i32..1000), 0..8),
        ) {
            let total = TICKS_PER_DAY + 5_000;
            let build = |inputs: &[(u64, i32)]| {
                let mut s = sim(&seed);
                for &(t, a) in inputs { s.submit(t, nudge(a)).unwrap(); }
                s
            };
            let mut whole = build(&inputs);
            whole.run_ticks(total).unwrap();

            let mut part = build(&inputs);
            part.run_ticks(split).unwrap();
            let snap = part.snapshot();
            let mut p = Pipeline::new();
            dev::install(&mut p);
            let mut resumed = Sim::restore(snap, p);
            resumed.run_ticks(total - split).unwrap();
            prop_assert_eq!(resumed.world().state_hash(), whole.world().state_hash());
        }
    }
}
