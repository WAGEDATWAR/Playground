//! **Orchard**, a small complete game on Oberon (ED-017): trees are planted, rain falls, trees grow and bear
//! fruit. It has no window and nothing to do with Playground.
//!
//! It is here for two reasons. It proves the kernel boundary: if this crate ever needs something from a `pg-*`
//! crate, the boundary is wrong. And it is the shortest answer to "what does a game have to write?": one kind,
//! two tables, two systems, one command, a calendar, one question for packs and the [`Game`] declaration at the end of this file.
#![forbid(unsafe_code)]

use ob_kernel::calendar::{Boundary, Cadence, Calendar};
use ob_kernel::canon::{Canon, CanonError, ToCanon};
use ob_kernel::event::Event;
use ob_kernel::game::{Game, StateModule, StateTable};
use ob_kernel::hooks::{resolved, Combiner, HookPoint};
use ob_kernel::id::{EntityId, KindId, KindSet};
use ob_kernel::input::{GameInput, NoInput};
use ob_kernel::pipeline::{EventSystem, Idle, System, TickCtx};
use ob_kernel::read::{ReadError, Reader};
use ob_kernel::rng::{Key, Rng, Stream, StreamId, StreamSet};
use ob_kernel::slot::{Slot, SlotSet};
use ob_kernel::table::Table;
use ob_kernel::world::{read_table, RestoreError, World};
use std::num::NonZeroU64;
use std::sync::OnceLock;

/// An orchard day. Nothing in the kernel knows about it.
pub const TICKS_PER_DAY: u64 = 60;
/// How many days each season lasts: spring, summer, autumn, winter. They differ on purpose, so a season is
/// something only the calendar can work out.
pub const SEASON_DAYS: [u64; 4] = [4, 6, 3, 2];
/// How tall a tree has to be to bear fruit.
const FULL_GROWN: i64 = 400;

pub const TREE: KindId = KindId::new(1, "tree");
const RAIN: StreamId = StreamId::new("weather.rain");
const WEATHER: Slot = Slot::new(1, "Weather");
const GROWTH: Slot = Slot::new(2, "Growth");
/// Packs hear about the tick last.
const PACKS: Slot = Slot::new(3, "Packs");

/// Where the game asks packs for a number. With no packs nothing is asked and trees grow as they always did.
pub const HOOK_POINTS: &[HookPoint] = &[HookPoint {
    id: "tree.growth",
    combiner: Combiner::Sum,
    min: 0,
    max: 100,
    default: 20,
    since: "0.1",
    summary: "How much a tree grows when it drinks",
    context: "{ tick: number, tree: Entity }",
    pair: false,
}];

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

    fn accepts_components(&self, entity: EntityId) -> bool {
        self.trees.contains(entity)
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

/// Four times a day each tree drinks and grows; a grown tree turns water into fruit instead.
struct Growth;

impl System<Orchard> for Growth {
    fn id(&self) -> &str {
        GROWTH.name()
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, Orchard>) {
        let ids: Vec<EntityId> = ctx.world.game.trees.iter().map(|(id, _)| id).collect();
        for id in ids {
            let growth = resolved(ctx.hooks, HOOK_POINTS.first(), &*ctx.world, id).unwrap_or(20);
            let state = &mut ctx.world.game;
            let Some(tree) = state.trees.get_mut(id).filter(|_| state.water > 0) else {
                continue;
            };
            state.water -= 1;
            if tree.height < FULL_GROWN {
                tree.height += growth;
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

pub const DAWN: Boundary = Boundary::new("dawn");
pub const SEASON: Boundary = Boundary::new("season");
/// A quarter of a day. Nothing needs a name for it, so it is a number of ticks and not a boundary.
const DRINK: NonZeroU64 = NonZeroU64::new(TICKS_PER_DAY / 4).expect("not zero");

/// What the sky shows: the day, the season (counted from the first spring), and what has just begun.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sky {
    pub day: u64,
    pub season: u64,
    pub dawn: bool,
    pub new_season: bool,
}

impl Sky {
    /// The sky on this tick.
    pub fn at(tick: u64) -> Sky {
        let day = tick / TICKS_PER_DAY;
        let dawn = tick.is_multiple_of(TICKS_PER_DAY);
        let year: u64 = SEASON_DAYS.iter().sum();
        let (mut season, mut day_of_season) = (day / year * 4, day % year);
        for days in SEASON_DAYS {
            if day_of_season < days {
                break;
            }
            day_of_season -= days;
            season += 1;
        }
        Sky {
            day,
            season,
            dawn,
            new_season: dawn && day_of_season == 0,
        }
    }
}

impl Calendar<Orchard> for Sky {
    const BOUNDARIES: &'static [Boundary] = &[DAWN, SEASON];
    const CHECKPOINT: Boundary = SEASON;

    fn read(world: &OrchardWorld) -> Sky {
        Sky::at(world.clock.tick())
    }

    fn crossed(&self, boundary: Boundary) -> bool {
        match boundary {
            DAWN => self.dawn,
            SEASON => self.new_season,
            _ => false,
        }
    }

    fn period(&self) -> u64 {
        self.season
    }
}

impl Game for Orchard {
    type State = OrchardState;
    type Command = Command;
    type Setting = NoInput;
    type Content = ();
    type Services = ();
    type Registries = ();
    type Calendar = Sky;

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
        SET.get_or_init(|| SlotSet::new([WEATHER, GROWTH, PACKS]).expect("three different slots"))
    }

    fn system(slot: Slot, _: &()) -> (Cadence, Box<dyn System<Orchard>>) {
        match slot {
            WEATHER => (Cadence::At(DAWN), Box::new(Weather)),
            GROWTH => (Cadence::Every(DRINK), Box::new(Growth)),
            PACKS => (Cadence::TICK, Box::new(EventSystem(PACKS.name()))),
            other => (Cadence::TICK, Box::new(Idle(other.name()))),
        }
    }

    fn hook_points() -> &'static [HookPoint] {
        HOOK_POINTS
    }
}
