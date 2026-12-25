use super::*;
use crate::keyframes::{SimFactory, TownFactory};
use ob_host::{FixedClock, MemLog, MemStorage};
use ob_runtime::control::{RunEvent, RunState, Speed};
use ob_runtime::pool::WorkerPool;
use pg_core::commands::Command;
use pg_core::id::Kind;
use pg_core::map::{MapKind, Tile};
use pg_core::world::TownWorld;
use std::time::Duration;

struct Rig {
    lp: SimLoop,
    clock: Arc<FixedClock>,
    storage: Arc<MemStorage>,
    focus: Focus,
}

fn world() -> WorldState {
    let mut w = WorldState::new("Loop Town", "loop-seed");
    let m = w.create_map(MapKind::Overworld, 30, 24).unwrap();
    for i in 0..5 {
        w.spawn_pawn(&format!("P{i}"), m, Tile::new(i, 0)).unwrap();
    }
    w
}

fn rig(threads: usize) -> Rig {
    let clock = Arc::new(FixedClock::new());
    let storage = Arc::new(MemStorage::new());
    let focus = Focus::default();
    let services = LoopServices {
        clock: clock.clone(),
        storage: storage.clone(),
        log: Arc::new(MemLog::new()),
        pool: Arc::new(WorkerPool::new(2)),
        thumbnailer: None,
        console: None,
    };
    let game = TownLoop {
        focus: Some(Arc::clone(&focus)),
        ..TownLoop::default()
    };
    let cfg = LoopConfig {
        keyframe_interval_ticks: 300,
        ..LoopConfig::new("town", "0.0.1")
    };
    Rig {
        lp: SimLoop::new(SimFactory::dev(None, threads), world(), services, game, cfg),
        clock,
        storage,
        focus,
    }
}

impl Rig {
    fn advance(&mut self, ms: u64) -> Vec<LoopEvent> {
        self.clock.advance(Duration::from_millis(ms));
        self.lp.frame()
    }

    fn tick(&self) -> u64 {
        self.lp.sim().world().clock.tick()
    }

    fn resume(&mut self, s: Speed) {
        self.lp.control(Control::Run(RunEvent::Resume(s)));
    }
}

/// 14,400 ticks a day.
#[test]
fn a_day_lasts_24_real_minutes_at_normal_speed() {
    let per_day = pg_core::time::TICKS_PER_DAY;
    assert_eq!(per_day / Speed::Normal.ticks_per_second(), 24 * 60);
}

#[test]
fn the_outcome_does_not_depend_on_how_frames_fall_or_how_many_threads_help() {
    let mut a = rig(1);
    let mut b = rig(4);
    for r in [&mut a, &mut b] {
        r.resume(Speed::Fast);
        r.advance(0);
    }
    for _ in 0..300 {
        a.advance(100); // 3 ticks per frame
    }
    for _ in 0..50 {
        b.advance(600); // 18 ticks per frame
    }
    assert_eq!((a.tick(), b.tick()), (900, 900));
    assert_eq!(
        a.lp.sim().world().state_hash(),
        b.lp.sim().world().state_hash()
    );
}

#[test]
fn the_ui_gets_published_snapshots_that_follow_the_world() {
    let mut r = rig(1);
    let publisher = r.lp.publisher();
    let v0 = publisher.version();
    r.resume(Speed::Fast);
    r.advance(0);
    r.advance(1_000);
    let s = publisher.latest();
    assert_eq!((s.tick, s.pawns.len(), s.maps.len()), (30, 5, 1));
    assert_eq!(s.run, RunState::Running(Speed::Fast));
    assert!(publisher.version() > v0);
    // A frame in which nothing changed publishes nothing new.
    r.lp.control(Control::Run(RunEvent::Pause));
    r.advance(10);
    let v = publisher.version();
    r.advance(10);
    assert_eq!(publisher.version(), v);
    // Until someone looks at a resident.
    let ann = EntityId::new(Kind::Pawn, 1);
    *r.focus.lock().unwrap() = Some(ann);
    r.advance(10);
    assert_eq!(publisher.version(), v + 1);
    assert_eq!(
        publisher.latest().resident.as_ref().map(|x| x.id),
        Some(ann)
    );
}

#[test]
fn a_cut_bundle_is_a_playground_bundle_that_replays() {
    let mut r = rig(1);
    r.resume(Speed::Fast);
    r.advance(0);
    for _ in 0..25 {
        r.advance(1_000);
        r.lp.control(Control::Command(Command::DevNudge { amount: 3 }));
    }
    let cut = r.lp.control(Control::CutBundle);
    let [LoopEvent::BundleWritten(Some(name))] = &cut[..] else {
        panic!("{cut:?}");
    };
    assert!(
        name.starts_with("crash/") && name.ends_with(".pgbundle"),
        "{name}"
    );
    let bytes = r.storage.get_raw(name).unwrap();
    let b = pg_persist::logfile::Bundle::decode(&bytes).unwrap();
    assert_eq!((b.app_version.as_str(), b.log.start_tick()), ("0.0.1", 600));
    let mut sim = pg_core::replay::build_sim(&b.log, None).unwrap();
    sim.run_ticks(b.log.ticks).unwrap();
    assert_eq!(sim.world().state_hash(), r.lp.sim().world().state_hash());
}
