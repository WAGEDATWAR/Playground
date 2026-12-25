//! Shared fixtures for this crate's tests: `ob-sample`'s Orchard, with a view and files of its own.

use crate::keyframes::SimFactory;
use crate::pool::WorkerPool;
use crate::sim_loop::{LoopConfig, LoopGame, LoopServices, LoopStatus, SimLoop};
use ob_content::events::{Category, EventCatalog, EventDef};
use ob_content::schema::ParamSchema;
use ob_host::{FixedClock, MemLog, MemStorage, Severity};
use ob_kernel::event::Event;
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::{Pipeline, Placement, System, TickCtx};
use ob_kernel::sim::Sim;
use ob_persist::codec::FileKind;
use ob_persist::migrate::Migrations;
use ob_persist::{Names, Saves};
use ob_sample::{Command, Orchard, OrchardWorld};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OrchardSaves;

const fn file(magic: [u8; 8], extension: &'static str) -> FileKind {
    FileKind {
        product: "Orchard",
        magic,
        extension,
    }
}

impl Saves for OrchardSaves {
    type Game = Orchard;
    const NAMES: Names = Names {
        product: "Orchard",
        save: file(*b"ORSAVE\0\x01", "orsave"),
        log: file(*b"ORRLOG\0\x01", "orlog"),
        bundle: file(*b"ORBNDL\0\x01", "orbundle"),
        manifest_format: "orchard-world",
        export_format: "orchard-export",
        bundle_format: "orchard-bugbundle",
    };
    const COUNTS: &'static [&'static str] = &["trees"];

    fn counts(world: &OrchardWorld) -> Vec<u32> {
        vec![world.game.trees.len() as u32]
    }

    fn migrations() -> Migrations {
        Migrations::none("Orchard", 1)
    }
}

/// The orchard's events: rain is not worth a line in the console.
pub fn orchard_events() -> &'static EventCatalog {
    static EVENTS: OnceLock<EventCatalog> = OnceLock::new();
    EVENTS.get_or_init(|| {
        let mut c = EventCatalog::engine();
        for (kind, severity) in [
            ("rain.fell", Severity::Debug),
            ("tree.planted", Severity::Info),
        ] {
            c.declare(EventDef {
                kind: kind.into(),
                category: Category::new("orchard"),
                fields: ParamSchema::new(),
                default_visible: true,
                summary: String::new(),
                severity,
            });
        }
        c
    })
}

/// What a player of the orchard sees.
pub struct OrchardView {
    pub tick: u64,
    pub trees: usize,
    /// The tallest tree the gardener looks after, while they look at it.
    pub looked_at: bool,
    pub run: crate::control::RunState,
    pub checkpoint_hash: String,
    pub keyframes: Vec<u64>,
    pub keyframe_hash: String,
    pub events: Vec<Event>,
}

/// The game's side of the loop: it counts plantings and may look at a tree.
#[derive(Clone, Default)]
pub struct Gardener {
    pub looking: Arc<std::sync::atomic::AtomicBool>,
    pub ticks_seen: Arc<AtomicU64>,
}

impl LoopGame for Gardener {
    type Game = Orchard;
    type Saves = OrchardSaves;
    type View = OrchardView;

    fn catalog() -> &'static EventCatalog {
        orchard_events()
    }

    fn view(
        &mut self,
        sim: &mut Sim<Orchard>,
        status: LoopStatus<'_>,
        previous: Option<&OrchardView>,
        events: &[Event],
    ) -> OrchardView {
        let mut tail = previous.map_or_else(Vec::new, |p| p.events.clone());
        tail.extend_from_slice(events);
        OrchardView {
            tick: sim.world().clock.tick(),
            trees: sim.world().game.trees.len(),
            looked_at: self.looking.load(Ordering::SeqCst),
            run: status.run,
            checkpoint_hash: status.checkpoint_hash.to_owned(),
            keyframes: status.keyframes,
            keyframe_hash: status.keyframe_hash,
            events: tail,
        }
    }

    fn after_tick(&mut self, _sim: &mut Sim<Orchard>, tick: u64, _events: &[Event]) -> bool {
        self.ticks_seen.store(tick, Ordering::SeqCst);
        false
    }

    fn outdated(&self, _tick: u64, shown: &OrchardView) -> bool {
        shown.looked_at != self.looking.load(Ordering::SeqCst)
    }

    fn recent_events(view: &OrchardView) -> &[Event] {
        &view.events
    }
}

pub fn plant(sort: &str) -> Command {
    Command::Plant {
        sort: sort.to_owned(),
    }
}

pub fn input(cmd: Command) -> SimInput<Orchard> {
    SimInput::Command { actor: None, cmd }
}

pub fn factory(threads: usize) -> SimFactory<Orchard> {
    SimFactory::new(Arc::new(Pipeline::new)).with_threads(threads)
}

/// A factory whose pipelines run one more system, last.
pub fn factory_with<S: System<Orchard> + 'static>(make: fn() -> S) -> SimFactory<Orchard> {
    SimFactory::new(Arc::new(move || {
        let mut p = Pipeline::new();
        p.add_extension(
            ob_kernel::slot::Slot::new(3, "Packs"),
            Placement::After,
            ob_kernel::calendar::Cadence::TICK,
            Box::new(make()),
        )
        .unwrap();
        p
    }))
}

/// A deliberately broken system: what it does depends on a counter shared by every sim in the process, i.e. on
/// something that is not part of the simulation's inputs.
pub struct Leaky;

static LEAK: AtomicU64 = AtomicU64::new(0);

impl System<Orchard> for Leaky {
    fn id(&self) -> &str {
        "test.leaky"
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, Orchard>) {
        let first = ctx.world.game.trees.iter().next().map(|(id, _)| id);
        if let Some(tree) = first.and_then(|id| ctx.world.game.trees.get_mut(id)) {
            tree.fruit += (LEAK.fetch_add(1, Ordering::SeqCst) % 7) as i64;
        }
    }
}

/// An orchard of five trees, on its first tick.
pub fn world() -> OrchardWorld {
    let mut sim = factory(1).new_sim(OrchardWorld::new("Loop Orchard", "loop-seed"));
    for i in 0..5 {
        sim.submit(0, input(plant(&format!("s{i}")))).unwrap();
    }
    sim.run_ticks(1).unwrap();
    let mut w = sim.world().clone();
    w.clock = OrchardWorld::new("", "").clock;
    w
}

/// A loop over [`world`] with a fake clock and memory for a disk.
pub struct Rig {
    pub lp: SimLoop<Gardener>,
    pub clock: Arc<FixedClock>,
    pub storage: Arc<MemStorage>,
    pub log: Arc<MemLog>,
    pub gardener: Gardener,
}

pub fn rig_with(factory: SimFactory<Orchard>, cfg: LoopConfig) -> Rig {
    let clock = Arc::new(FixedClock::new());
    let storage = Arc::new(MemStorage::new());
    let log = Arc::new(MemLog::new());
    let gardener = Gardener::default();
    let services = LoopServices {
        clock: clock.clone(),
        storage: storage.clone(),
        log: log.clone(),
        pool: Arc::new(WorkerPool::new(2)),
        thumbnailer: None,
        console: None,
    };
    Rig {
        lp: SimLoop::new(factory, world(), services, gardener.clone(), cfg),
        clock,
        storage,
        log,
        gardener,
    }
}

pub fn config() -> LoopConfig {
    LoopConfig::new("orchard", "9.9.9")
}
