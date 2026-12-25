//! A tiny game for the kernel's own tests: ponds with fish in them, and the weather. (`ob-sample` is the one to
//! read as an example.) It shares nothing with
//! Playground, so whatever compiles against it needs no Playground type.

use crate::calendar::{Boundary, Cadence, Calendar};
use crate::canon::{Canon, CanonError, ToCanon};
use crate::event::Event;
use crate::game::{Game, StateModule, StateTable};
use crate::hooks::{Combiner, HookPoint};
use crate::id::{EntityId, KindId, KindSet};
use crate::input::GameInput;
use crate::pipeline::{EventSystem, Idle, System, TickCtx};
use crate::read::{ReadError, Reader};
use crate::rng::{StreamId, StreamSet};
use crate::slot::{Slot, SlotSet};
use crate::table::Table;
use crate::world::{read_table, RestoreError, World};
use std::sync::OnceLock;

pub const POND: KindId = KindId::new(1, "pond");
pub const FISH: KindId = KindId::new(2, "fish");
pub const RIPPLES: StreamId = StreamId::new("water.ripples");

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Ponds;

pub type PondWorld = World<Ponds>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fish {
    pub id: EntityId,
    pub grams: i64,
}

impl ToCanon for Fish {
    fn to_canon(&self) -> Canon {
        Canon::map([("grams", self.grams.to_canon()), ("id", self.id.to_canon())])
    }
}

impl Fish {
    fn from_reader(r: Reader<'_>) -> Result<Fish, ReadError> {
        r.only(&["grams", "id"])?;
        Ok(Fish {
            id: r.child("id")?.reader().entity_id(Ponds::kinds())?,
            grams: r.child("grams")?.reader().i64()?,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PondState {
    pub rain: i64,
    pub fish: Table<Fish>,
    /// Derived: the weight of all fish.
    pub total: i64,
}

impl StateModule for PondState {
    fn tables(&self) -> Vec<(&'static str, StateTable<'_>)> {
        // Out of name order on purpose: the kernel sorts.
        vec![
            ("rain", StateTable::Value(&self.rain)),
            ("fish", StateTable::of(&self.fish)),
        ]
    }

    fn read(r: &Reader<'_>) -> Result<PondState, RestoreError> {
        Ok(PondState {
            rain: r.child("rain")?.reader().i64()?,
            fish: read_table(r, "fish", Fish::from_reader, |f| f.id)?,
            total: 0,
        })
    }

    fn rebuild_derived(&mut self) {
        self.total = self.fish.iter().map(|(_, f)| f.grams).sum();
    }

    fn accepts_components(&self, entity: EntityId) -> bool {
        self.fish.contains(entity)
    }
}

/// The command: puts a fish of this weight in the pond.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stock(pub i64);

impl ToCanon for Stock {
    fn to_canon(&self) -> Canon {
        Canon::map([("type", Canon::str("stock")), ("grams", self.0.to_canon())])
    }
}

impl GameInput<Ponds> for Stock {
    fn from_canon(c: &Canon) -> Result<Stock, CanonError> {
        let grams = c.field("grams")?.as_i64();
        grams
            .map(Stock)
            .ok_or_else(|| CanonError::new("'grams' must be a number"))
    }

    fn apply(&self, w: &mut PondWorld, _: Option<&()>, tick: u64, events: &mut Vec<Event>) {
        if self.0 <= 0 {
            return events.push(Event::rejected(tick, "stock", "a fish weighs something"));
        }
        let id = w.id_counters.allocate(FISH).unwrap();
        w.game.fish.insert(id, Fish { id, grams: self.0 }).unwrap();
        w.rebuild_derived();
        events.push(Event::new(tick, "fish.stocked", id.to_canon()));
    }
}

/// The setting: how much it rains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rain(pub i64);

impl ToCanon for Rain {
    fn to_canon(&self) -> Canon {
        self.0.to_canon()
    }
}

impl GameInput<Ponds> for Rain {
    fn from_canon(c: &Canon) -> Result<Rain, CanonError> {
        c.as_i64()
            .map(Rain)
            .ok_or_else(|| CanonError::new("bad rain"))
    }

    fn apply(&self, w: &mut PondWorld, _: Option<&()>, _: u64, _: &mut Vec<Event>) {
        w.game.rain = self.0;
    }
}

pub const FEED: Slot = Slot::new(1, "Feed");
pub const TELL: Slot = Slot::new(2, "Tell");
pub const REST: Slot = Slot::new(3, "Rest");
/// The only thing a pond knows about time: the tide comes in.
pub const HIGH_TIDE: Boundary = Boundary::new("high_tide");
/// Ticks from one high tide to the next.
pub const TIDE: u64 = 10;

/// Every fish gains as many grams as it rains.
struct Feed;

impl System<Ponds> for Feed {
    fn id(&self) -> &str {
        FEED.name()
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, Ponds>) {
        let rain = ctx.world.game.rain;
        for (_, f) in ctx.world.game.fish.iter_mut() {
            f.grams += rain;
        }
        ctx.world.rebuild_derived();
    }
}

/// The calendar: the tick.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Tide(pub u64);

impl Calendar<Ponds> for Tide {
    const BOUNDARIES: &'static [Boundary] = &[HIGH_TIDE];
    const CHECKPOINT: Boundary = HIGH_TIDE;

    fn read(world: &PondWorld) -> Tide {
        Tide(world.clock.tick())
    }

    fn crossed(&self, boundary: Boundary) -> bool {
        boundary == HIGH_TIDE && self.0.is_multiple_of(TIDE)
    }

    fn period(&self) -> u64 {
        self.0 / TIDE
    }
}

impl Game for Ponds {
    type State = PondState;
    type Command = Stock;
    type Setting = Rain;
    type Content = ();
    type Services = ();
    type Registries = ();
    type Calendar = Tide;
    const SCHEMA_VERSION: u32 = 7;
    const HASH_DOMAIN: &'static str = "ponds-v1";
    const REPLAY_FORMAT: &'static str = "ponds-replay";
    const REPLAY_VERSION: u32 = 2;
    const PROFILE: &'static str = "ponds";

    fn kinds() -> &'static KindSet {
        static SET: OnceLock<KindSet> = OnceLock::new();
        SET.get_or_init(|| KindSet::new([POND, FISH]).unwrap())
    }

    fn streams() -> &'static StreamSet {
        static SET: OnceLock<StreamSet> = OnceLock::new();
        SET.get_or_init(|| StreamSet::new([RIPPLES]).unwrap())
    }

    fn slots() -> &'static SlotSet {
        static SET: OnceLock<SlotSet> = OnceLock::new();
        SET.get_or_init(|| SlotSet::new([FEED, TELL, REST]).unwrap())
    }

    fn system(slot: Slot, _: &()) -> (Cadence, Box<dyn System<Ponds>>) {
        match slot {
            FEED => (Cadence::TICK, Box::new(Feed)),
            TELL => (Cadence::TICK, Box::new(EventSystem(TELL.name()))),
            other => (Cadence::At(HIGH_TIDE), Box::new(Idle(other.name()))),
        }
    }

    /// Counts splashes in a stream counter, which is as good a place as any.
    fn on_event(world: &mut PondWorld, event: &Event) {
        if event.kind == "splash" {
            world.next_stream_counter("splashes");
        }
    }

    fn check_events(events: &[Event]) -> Vec<String> {
        let bad = events.iter().filter(|e| e.kind == "flood");
        bad.map(|e| format!("{} at {}", e.kind, e.tick)).collect()
    }

    fn hook_points() -> &'static [HookPoint] {
        HOOKS
    }
}

/// One question about a fish, one about a pair of them.
pub static HOOKS: &[HookPoint] = &[hook("fish.appetite", false), hook("fish.trust", true)];

const fn hook(id: &'static str, pair: bool) -> HookPoint {
    HookPoint {
        id,
        combiner: Combiner::Sum,
        min: -10,
        max: 10,
        default: 0,
        since: "1",
        summary: "",
        context: "",
        pair,
    }
}

/// A world with fish of these weights.
pub fn pond(grams: &[i64]) -> PondWorld {
    let mut w = PondWorld::new("Pond", "seed");
    for g in grams {
        let id = w.id_counters.allocate(FISH).unwrap();
        w.game.fish.insert(id, Fish { id, grams: *g }).unwrap();
    }
    w.rebuild_derived();
    w
}
