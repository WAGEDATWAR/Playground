//! **Orchard**, a small complete game on Oberon (ED-017): trees are planted, rain falls, trees grow and bear
//! fruit. It has no window and nothing to do with Playground.
//!
//! It is here for two reasons. It proves the kernel boundary: if this crate ever needs something from a `pg-*`
//! crate, the boundary is wrong. And it is the shortest answer to "what does a game have to write?": one kind,
//! two tables, two systems, one command and the [`Game`] declaration at the end of this file.
#![forbid(unsafe_code)]

use ob_kernel::canon::{Canon, CanonError, ToCanon};
use ob_kernel::event::Event;
use ob_kernel::game::{Game, StateModule, StateTable};
use ob_kernel::id::{EntityId, KindId, KindSet};
use ob_kernel::input::{GameInput, NoInput};
use ob_kernel::pipeline::{Idle, System, TickCtx};
use ob_kernel::read::{ReadError, Reader};
use ob_kernel::rng::{Key, Rng, Stream, StreamId, StreamSet};
use ob_kernel::slot::{Slot, SlotSet};
use ob_kernel::table::Table;
use ob_kernel::world::{read_table, RestoreError, World};
use std::sync::OnceLock;

/// An orchard day. Nothing in the kernel knows about it.
pub const TICKS_PER_DAY: u64 = 60;
/// How tall a tree has to be to bear fruit.
const FULL_GROWN: i64 = 400;

pub const TREE: KindId = KindId::new(1, "tree");
const RAIN: StreamId = StreamId::new("weather.rain");
const WEATHER: Slot = Slot::new(1, "Weather");
const GROWTH: Slot = Slot::new(2, "Growth");

/// The game, as the kernel sees it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Orchard;

pub type OrchardWorld = World<Orchard>;

// ---- state: two tables ----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    pub id: EntityId,
    pub sort: String,
    pub height: i64,
    pub fruit: i64,
}

impl ToCanon for Tree {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("fruit", self.fruit.to_canon()),
            ("height", self.height.to_canon()),
            ("id", self.id.to_canon()),
            ("sort", self.sort.to_canon()),
        ])
    }
}

impl Tree {
    fn from_reader(r: Reader<'_>) -> Result<Tree, ReadError> {
        r.only(&["fruit", "height", "id", "sort"])?;
        Ok(Tree {
            id: r.child("id")?.reader().entity_id(Orchard::kinds())?,
            sort: r.child("sort")?.reader().str()?.to_owned(),
            height: r.child("height")?.reader().i64()?,
            fruit: r.child("fruit")?.reader().i64()?,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrchardState {
    pub trees: Table<Tree>,
    /// How wet the ground is.
    pub water: i64,
}

impl StateModule for OrchardState {
    fn tables(&self) -> Vec<(&'static str, StateTable<'_>)> {
        vec![
            ("trees", StateTable::of(&self.trees)),
            ("water", StateTable::Value(&self.water)),
        ]
    }

    fn read(r: &Reader<'_>) -> Result<OrchardState, RestoreError> {
        Ok(OrchardState {
            trees: read_table(r, "trees", Tree::from_reader, |t| t.id)?,
            water: r.child("water")?.reader().i64()?,
        })
    }
}

// ---- the command ----------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Plants a tree of this sort.
    Plant { sort: String },
}

impl ToCanon for Command {
    fn to_canon(&self) -> Canon {
        match self {
            Command::Plant { sort } => {
                Canon::map([("type", Canon::str("plant")), ("sort", sort.to_canon())])
            }
        }
    }
}

impl GameInput<Orchard> for Command {
    fn from_canon(c: &Canon) -> Result<Command, CanonError> {
        match (c.field("type")?.as_str(), c.field("sort")?.as_str()) {
            (Some("plant"), Some(sort)) => Ok(Command::Plant {
                sort: sort.to_owned(),
            }),
            _ => Err(CanonError::new("expected a plant command")),
        }
    }

    fn apply(
        &self,
        world: &mut OrchardWorld,
        _content: Option<&()>,
        tick: u64,
        events: &mut Vec<Event>,
    ) {
        let Command::Plant { sort } = self;
        if sort.is_empty() {
            events.push(Event::rejected(tick, "plant", "a tree needs a sort"));
            return;
        }
        match world.id_counters.allocate(TREE) {
            Ok(id) => {
                let tree = Tree {
                    id,
                    sort: sort.clone(),
                    height: 0,
                    fruit: 0,
                };
                // Fresh ids are unique, so this cannot collide.
                let _ = world.game.trees.insert(id, tree);
                events.push(Event::new(
                    tick,
                    "tree.planted",
                    Canon::map([("tree", id.to_canon())]),
                ));
            }
            Err(e) => events.push(Event::rejected(tick, "plant", &e.to_string())),
        }
    }
}

// ---- the systems ----------------------------------------------------------------------------------------

/// Every day it rains a little, or not.
struct Weather;

impl System<Orchard> for Weather {
    fn id(&self) -> &str {
        WEATHER.name()
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, Orchard>) {
        let day = i64::try_from(ctx.flags.day).unwrap_or(i64::MAX);
        let rng = Rng::new(ctx.world.seed(), Stream::Game(RAIN), &[Key::Int(day)]);
        let rain = i64::from(rng.int_in(0, 0, 100).unwrap_or(0));
        ctx.world.game.water = ctx.world.game.water.saturating_add(rain).min(300);
        ctx.emit("rain.fell", Canon::map([("amount", rain.to_canon())]));
    }
}

/// Every tick each tree drinks and grows; a grown tree turns water into fruit instead.
struct Growth;

impl System<Orchard> for Growth {
    fn id(&self) -> &str {
        GROWTH.name()
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, Orchard>) {
        let ids: Vec<EntityId> = ctx.world.game.trees.iter().map(|(id, _)| id).collect();
        for id in ids {
            let state = &mut ctx.world.game;
            let Some(tree) = state.trees.get_mut(id).filter(|_| state.water > 0) else {
                continue;
            };
            state.water -= 1;
            if tree.height < FULL_GROWN {
                tree.height += 10;
            } else {
                tree.fruit = tree.fruit.saturating_add(1);
            }
            let first_fruit = tree.fruit == 1;
            ctx.mark_changed(id);
            if first_fruit {
                ctx.emit("tree.bears", Canon::map([("tree", id.to_canon())]));
            }
        }
    }
}

// ---- the declaration ------------------------------------------------------------------------------------

/// Which day it is, and whether it has just begun.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sky {
    pub day: u64,
    pub dawn: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pace {
    Always,
    AtDawn,
}

impl Game for Orchard {
    type State = OrchardState;
    type Command = Command;
    type Setting = NoInput;
    type Content = ();
    type Services = ();
    type Registries = ();
    type Flags = Sky;
    type Cadence = Pace;

    const SCHEMA_VERSION: u32 = 1;
    const HASH_DOMAIN: &'static str = "orchard-rows-v1";
    const REPLAY_FORMAT: &'static str = "orchard-replay";
    const REPLAY_VERSION: u32 = 1;
    const PROFILE: &'static str = "orchard";

    fn kinds() -> &'static KindSet {
        static SET: OnceLock<KindSet> = OnceLock::new();
        SET.get_or_init(|| KindSet::new([TREE]).expect("one kind cannot clash"))
    }

    fn streams() -> &'static StreamSet {
        static SET: OnceLock<StreamSet> = OnceLock::new();
        SET.get_or_init(|| StreamSet::new([RAIN]).expect("one stream cannot clash"))
    }

    fn slots() -> &'static SlotSet {
        static SET: OnceLock<SlotSet> = OnceLock::new();
        SET.get_or_init(|| SlotSet::new([WEATHER, GROWTH]).expect("two different slots"))
    }

    fn system(slot: Slot, _: &()) -> (Pace, Box<dyn System<Orchard>>) {
        match slot {
            WEATHER => (Pace::AtDawn, Box::new(Weather)),
            GROWTH => (Pace::Always, Box::new(Growth)),
            other => (Pace::Always, Box::new(Idle(other.name()))),
        }
    }

    fn flags(world: &OrchardWorld) -> Sky {
        let tick = world.clock.tick();
        Sky {
            day: tick / TICKS_PER_DAY,
            dawn: tick.is_multiple_of(TICKS_PER_DAY),
        }
    }

    fn due(cadence: Pace, sky: &Sky) -> bool {
        cadence == Pace::Always || sky.dawn
    }

    fn day_begun(sky: &Sky) -> Option<u64> {
        sky.dawn.then_some(sky.day)
    }
}
