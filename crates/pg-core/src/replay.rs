//! Replay logs of Playground towns (Blueprint §5.3, §18.3, §20). The machinery is the kernel's
//! (`ob_kernel::replay`); this module names its types for Playground.

use crate::world::Playground;
pub use ob_kernel::replay::{
    bisect, build_sim, diff_logs, replay, CheckpointMismatch, CheckpointRecord, ContentRefRecord,
    LogDiff, Mismatch, ReplayError, ReplayOutcome,
};

pub type ReplayLog = ob_kernel::replay::ReplayLog<Playground>;
pub type StartState = ob_kernel::replay::StartState<Playground>;
pub type BisectResult = ob_kernel::replay::BisectResult<Playground>;

pub const REPLAY_FORMAT: &str = "playground-replay";
pub const REPLAY_VERSION: u32 = 4;

/// The set of systems recorded runs use: the pipeline with the dev scaffolding ([`crate::dev::install`]).
pub const PROFILE_DEV: &str = "dev";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon::{Canon, ToCanon};
    use crate::content::load_pack;
    use crate::content::ContentSet;
    use crate::id::{EntityId, Kind};
    use crate::input::{Command, SettingChange, SimInput};
    use crate::map::Tile;
    use crate::sim::{Sim, TownSim};
    use crate::time::TICKS_PER_DAY;
    use crate::world::WorldState;
    use ob_content::{ComponentRegistry, Limits, MemoryPack};
    use std::sync::Arc;

    fn cmd(c: Command) -> SimInput {
        SimInput::Command {
            actor: None,
            cmd: c,
        }
    }

    fn recorded_with(days: u64, first_nudge: i32) -> ReplayLog {
        let mut sim = Sim::with_dev_systems(WorldState::new("Replay Town", "replay-seed"));
        sim.submit(
            50,
            cmd(Command::DevNudge {
                amount: first_nudge,
            }),
        )
        .unwrap();
        sim.submit(
            9_000,
            SimInput::SettingChange(SettingChange::SlotMinutes(60)),
        )
        .unwrap();
        sim.submit(20_000, cmd(Command::DevNudge { amount: -77 }))
            .unwrap();
        sim.run_ticks(days * TICKS_PER_DAY).unwrap();
        ReplayLog::record(&sim)
    }

    fn recorded(days: u64) -> ReplayLog {
        recorded_with(days, 123)
    }

    fn content() -> Arc<ContentSet> {
        let pack = MemoryPack::new()
            .with("pack.json", r#"{"id":"base","name":"Base","version":"0.1.0"}"#)
            .with(
                "data/templates/t.json",
                r#"[{"id":"base.object","schema":1},{"id":"item.coin","schema":1,"extends":"base.object"}]"#,
            );
        Arc::new(
            ContentSet::build(
                vec![load_pack(&pack, &Limits::default()).unwrap()],
                ComponentRegistry::builtin(),
            )
            .unwrap(),
        )
    }

    #[test]
    fn a_recorded_run_replays_identically() {
        let log = recorded(3);
        assert_eq!(log.checkpoints.len(), 3);
        assert_eq!(log.inputs.len(), 3);
        assert!(
            log.checkpoints.iter().all(|d| d.tables.len() == 14),
            "per-table hashes are recorded"
        );
        let out = replay(&log, None).unwrap();
        assert!(out.ok(), "{:?}", out.mismatches);
    }

    #[test]
    fn the_log_survives_serialization() {
        let log = recorded(2);
        let text = log.to_canon().to_canonical_string();
        assert!(!text.contains('.'), "no floats can appear in a log");
        let back = ReplayLog::from_canon(&crate::canon::json::parse(&text).unwrap()).unwrap();
        assert_eq!(back, log);
        assert!(replay(&back, None).unwrap().ok());
    }

    #[test]
    fn tampering_is_detected_and_localized_to_a_table() {
        let mut log = recorded(3);
        if let Some(first) = log.inputs.first_mut() {
            first.input = cmd(Command::DevNudge { amount: 124 });
        }
        let out = replay(&log, None).unwrap();
        assert!(!out.ok());
        let day1 = out.mismatches.iter().find(|m| m.period == Some(1)).unwrap();
        assert_eq!(
            day1.tables,
            vec!["probe".to_owned()],
            "only the probe table changed"
        );
        assert!(
            out.mismatches.iter().any(|m| m.period.is_none()),
            "final hash must mismatch too"
        );

        let mut log = recorded(3);
        if let Some(d) = log.checkpoints.get_mut(1) {
            d.hash = "00".repeat(32);
        }
        let out = replay(&log, None).unwrap();
        let days: Vec<_> = out.mismatches.iter().map(|m| m.period).collect();
        assert_eq!(days, vec![Some(2)], "only the corrupted day is reported");
    }

    #[test]
    fn a_wrong_seed_or_profile_is_not_silently_accepted() {
        let mut log = recorded(1);
        log.seed_text = "other".into();
        assert!(!replay(&log, None).unwrap().ok());
        let mut log = recorded(1);
        log.profile = "mystery".into();
        assert_eq!(
            replay(&log, None),
            Err(ReplayError::UnknownProfile("mystery".into()))
        );
    }

    #[test]
    fn decoding_rejects_foreign_or_future_logs() {
        let mut c = recorded(1).to_canon();
        if let Canon::Map(m) = &mut c {
            m.insert("version".into(), Canon::Int(99));
        }
        assert!(ReplayLog::from_canon(&c).is_err());
        assert!(ReplayLog::from_canon(&Canon::map([("format", Canon::str("other"))])).is_err());
        let mut v1 = recorded(1).to_canon();
        if let Canon::Map(m) = &mut v1 {
            m.insert("version".into(), Canon::Int(1));
        }
        assert!(
            ReplayLog::from_canon(&v1).is_err(),
            "old log formats are refused, not guessed at"
        );
    }

    #[test]
    fn logs_with_a_map_and_pawns_replay_identically() {
        let map = EntityId::new(Kind::Map, 1);
        let mut sim = Sim::with_dev_systems(WorldState::new("Town", "pawns"));
        sim.submit(
            0,
            cmd(Command::DevCreateMap {
                w: 30,
                h: 24,
                style: 1,
            }),
        )
        .unwrap();
        for i in 0..6 {
            sim.submit(
                0,
                cmd(Command::DevSpawnPawn {
                    map,
                    at: None,
                    name: format!("P{i}"),
                }),
            )
            .unwrap();
        }
        sim.submit(
            500,
            cmd(Command::DevSetBlocked {
                map,
                at: Tile::new(5, 5),
                blocked: true,
            }),
        )
        .unwrap();
        sim.run_ticks(TICKS_PER_DAY / 2).unwrap();
        let log = ReplayLog::record(&sim);
        assert_eq!(log.inputs.len(), 8);
        assert!(replay(&log, None).unwrap().ok());
    }

    #[test]
    fn content_is_recorded_and_checked() {
        let c = content();
        let mut sim =
            Sim::with_dev_systems(WorldState::new("Town", "stuff")).with_content(Arc::clone(&c));
        sim.submit(
            0,
            cmd(Command::DevCreateMap {
                w: 10,
                h: 10,
                style: 0,
            }),
        )
        .unwrap();
        sim.submit(
            1,
            cmd(Command::DevSpawnObject {
                map: EntityId::new(Kind::Map, 1),
                at: Tile::new(2, 2),
                template: "item.coin".into(),
            }),
        )
        .unwrap();
        sim.run_ticks(100).unwrap();
        let log = ReplayLog::record(&sim);
        assert_eq!(log.content.len(), 1);
        assert_eq!(sim.world().game.objects.len(), 1);

        assert!(replay(&log, Some(Arc::clone(&c))).unwrap().ok());
        assert_eq!(replay(&log, None), Err(ReplayError::MissingContent));

        // Different content (a changed template) must be refused with a reason, not mis-replayed.
        let other_pack = MemoryPack::new()
            .with("pack.json", r#"{"id":"base","name":"Base","version":"0.1.0"}"#)
            .with(
                "data/templates/t.json",
                r#"[{"id":"base.object","schema":1},{"id":"item.coin","schema":1,"extends":"base.object","tags":["shiny"]}]"#,
            );
        let other = Arc::new(
            ContentSet::build(
                vec![load_pack(&other_pack, &Limits::default()).unwrap()],
                ComponentRegistry::builtin(),
            )
            .unwrap(),
        );
        match replay(&log, Some(other)) {
            Err(ReplayError::ContentMismatch(msg)) => {
                assert!(msg.contains("pack 'base' changed"), "{msg}")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn diff_finds_the_first_differing_input_day_and_table() {
        let a = recorded(3);
        assert!(diff_logs(&a, &a.clone()).identical());
        let b = recorded_with(3, 124);
        let d = diff_logs(&a, &b);
        assert!(!d.identical());
        assert_eq!(d.first_input_difference, Some(0));
        let m = d.first_checkpoint_mismatch.unwrap();
        assert_eq!((m.period, m.tick), (1, TICKS_PER_DAY));
        assert_eq!(m.tables, vec!["probe".to_owned()]);
        assert_eq!(d.final_tables, vec!["probe".to_owned()]);
        assert!(d.header_differences.is_empty());
    }

    #[test]
    fn diff_reports_header_differences() {
        let a = recorded(2);
        let mut b = a.clone();
        b.seed_text = "other".into();
        b.ticks += 1;
        let d = diff_logs(&a, &b);
        assert_eq!(d.header_differences.len(), 2, "{:?}", d.header_differences);
    }

    #[test]
    fn bisect_finds_the_exact_tick_where_two_runs_part() {
        // Identical until the nudge at tick 20_000 differs.
        let make = |last: i32| {
            let mut sim = Sim::with_dev_systems(WorldState::new("Town", "bisect"));
            sim.submit(50, cmd(Command::DevNudge { amount: 5 }))
                .unwrap();
            sim.submit(20_000, cmd(Command::DevNudge { amount: last }))
                .unwrap();
            sim.run_ticks(2 * TICKS_PER_DAY).unwrap();
            ReplayLog::record(&sim)
        };
        let (a, b) = (make(10), make(11));
        let r = bisect(&a, &b, None).unwrap();
        assert_eq!(r.first_diff_tick, Some(20_000));
        assert_eq!(r.tables, vec!["probe".to_owned()]);
        assert_eq!(r.applied_a.len(), 1);
        assert_eq!(r.applied_b.len(), 1);
        assert_ne!(r.applied_a, r.applied_b);
    }

    #[test]
    fn bisect_counts_ticks_from_the_start_of_a_trimmed_log() {
        // The last day both logs agree on ends at tick 28_800; the logs start at 5_000. The difference is
        // less than one start offset after it, so mixing the two scales would run past it.
        let make = |last: i32| {
            let mut sim = Sim::with_dev_systems(WorldState::new("Town", "bisect"));
            sim.submit(30_000, cmd(Command::DevNudge { amount: last }))
                .unwrap();
            sim.run_ticks(3 * TICKS_PER_DAY).unwrap();
            ReplayLog::record(&sim).trim(5_000, None).unwrap()
        };
        let r = bisect(&make(10), &make(11), None).unwrap();
        assert_eq!(r.first_diff_tick, Some(30_000));
    }

    #[test]
    fn bisect_of_identical_logs_finds_nothing() {
        let a = recorded(2);
        let r = bisect(&a, &a.clone(), None).unwrap();
        assert_eq!(r.first_diff_tick, None);
    }

    #[test]
    fn bisect_catches_a_difference_on_the_very_first_tick() {
        let make = |seed: &str| {
            let mut sim = Sim::with_dev_systems(WorldState::new("Town", seed));
            sim.submit(
                0,
                cmd(Command::DevCreateMap {
                    w: 12,
                    h: 12,
                    style: 1,
                }),
            )
            .unwrap();
            sim.run_ticks(100).unwrap();
            ReplayLog::record(&sim)
        };
        let r = bisect(&make("one"), &make("two"), None).unwrap();
        assert_eq!(r.first_diff_tick, Some(0));
        assert!(
            r.tables.contains(&"meta".to_owned()),
            "the seed text is in the meta table: {:?}",
            r.tables
        );
    }
    #[test]
    fn a_trimmed_log_replays_only_the_tail_and_reaches_the_same_hashes() {
        let log = recorded(3);
        let total = log.ticks;
        for at in [0, 1, 4_999, 5_000, 14_400, 20_001, 30_000, total] {
            let trimmed = log
                .trim(at, None)
                .unwrap_or_else(|e| panic!("trim at {at}: {e}"));
            assert_eq!(trimmed.start_tick(), at);
            assert_eq!(trimmed.ticks, total - at);
            assert!(
                trimmed.inputs.is_empty(),
                "everything still pending moved into the snapshot"
            );
            assert!(trimmed.checkpoints.iter().all(|d| d.tick > at));
            let out = replay(&trimmed, None).unwrap();
            assert!(out.ok(), "trim at {at}: {:?}", out.mismatches);
            assert_eq!(out.final_hash.to_hex(), log.final_hash);
        }
    }

    #[test]
    fn a_trimmed_log_survives_serialization_and_can_be_trimmed_again() {
        let log = recorded(3);
        let once = log.trim(9_000, None).unwrap();
        let text = once.to_canon().to_canonical_string();
        let back = ReplayLog::from_canon(&crate::canon::json::parse(&text).unwrap()).unwrap();
        assert_eq!(back.to_canon(), once.to_canon());
        assert!(replay(&back, None).unwrap().ok());
        let twice = back.trim(25_000, None).unwrap();
        assert_eq!(twice.start_tick(), 25_000);
        assert!(replay(&twice, None).unwrap().ok());
        // Out of range (before the start, or beyond the end) is an error, not a panic.
        assert!(matches!(
            back.trim(8_000, None),
            Err(ReplayError::BadStart(_))
        ));
        assert!(matches!(
            log.trim(log.ticks + 1, None),
            Err(ReplayError::BadStart(_))
        ));
    }

    #[test]
    fn untrimmed_logs_do_not_gain_a_start_field() {
        let text = recorded(1).to_canon().to_canonical_string();
        assert!(!text.contains("\"start\""));
    }

    #[test]
    fn a_corrupt_start_state_is_refused() {
        let mut log = recorded(2).trim(5_000, None).unwrap();
        if let Some(start) = &mut log.start {
            if let Canon::Map(m) = &mut start.world {
                m.insert("schema".into(), Canon::Int(99));
            }
        }
        assert!(matches!(replay(&log, None), Err(ReplayError::BadStart(_))));
    }

    #[test]
    fn bisect_names_the_entity_that_diverged() {
        use crate::commands::Command;
        use crate::id::{EntityId, Kind};
        use crate::map::Tile;
        let run = |walk: bool| {
            let mut sim = Sim::with_dev_systems(WorldState::new("Rows", "rows"));
            let cmd = |c| SimInput::Command {
                actor: None,
                cmd: c,
            };
            sim.submit(
                0,
                cmd(Command::DevCreateMap {
                    w: 20,
                    h: 20,
                    style: 0,
                }),
            )
            .unwrap();
            for i in 0..3 {
                sim.submit(
                    0,
                    cmd(Command::DevSpawnPawn {
                        map: EntityId::new(Kind::Map, 1),
                        at: Some(Tile::new(i, 0)),
                        name: format!("P{i}"),
                    }),
                )
                .unwrap();
            }
            if walk {
                sim.submit(
                    5,
                    cmd(Command::DevMove {
                        pawn: EntityId::new(Kind::Pawn, 2),
                        to: Tile::new(10, 10),
                    }),
                )
                .unwrap();
            }
            sim.run_ticks(200).unwrap();
            ReplayLog::record(&sim)
        };
        let r = bisect(&run(false), &run(true), None).unwrap();
        assert_eq!(r.first_diff_tick, Some(5));
        assert!(r.tables.contains(&"pawns".to_owned()));
        assert_eq!(
            r.rows,
            vec![("pawns".to_owned(), vec!["pawn_2".to_owned()])]
        );
    }
}
