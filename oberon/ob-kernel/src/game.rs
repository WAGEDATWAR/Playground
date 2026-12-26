//! What a game tells the kernel about itself (Oberon steps X4 to X6, D-105 to D-107, ED-020 to
//! ED-022).
//!
//! A game implements [`Game`] once, on a marker type, and [`StateModule`] on the struct that holds its tables.
//! Everything the kernel does is then written once for every game: what it does with a world (canonical form,
//! hashes, restore, pack components; [`crate::world`]), the tick ([`crate::sim`]), the input log
//! ([`crate::input`]) and replay ([`crate::replay`]). The generics are static: a game pays nothing at run time
//! for the kernel not knowing its types.
//!
//! What a tick means in time is the game's [`Calendar`].

use crate::calendar::{Cadence, Calendar, RESERVED_NAMES};
use crate::canon::{Canon, ToCanon};
use crate::event::Event;
use crate::hooks::HookPoint;
use crate::id::{EntityId, KindSet};
use crate::input::GameInput;
use crate::pipeline::{Pipeline, System};
use crate::read::Reader;
use crate::replay::ContentRefRecord;
use crate::rng::StreamSet;
use crate::slot::{Slot, SlotSet};
use crate::world::{RestoreError, World, KERNEL_FIELDS};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

/// One game on the kernel. Implement it on an empty marker type (`pub struct MyGame;`).
pub trait Game: Copy + fmt::Debug + Eq + Send + Sync + 'static {
    /// The game's own tables.
    type State: StateModule;

    /// The game's commands.
    type Command: GameInput<Self>;

    /// Changes to the game's world settings. They apply before the commands of the same tick.
    /// [`crate::input::NoInput`] for a game without settings.
    type Setting: GameInput<Self>;

    /// The loaded content commands and systems read; `()` for a game without content.
    type Content: GameContent;

    /// Derived helpers for the game's systems (caches, how work is spread over threads). Never saved or
    /// hashed, and never able to change a result.
    type Services: Default + Send;

    /// What the game's systems are built from and packs may add to before the first tick (Playground: the
    /// action registry); `()` when there is nothing.
    type Registries: Default + Send;

    /// What ticks add up to: the boundaries systems can wait for, and when the state hash is recorded.
    type Calendar: Calendar<Self>;

    /// The version of the saved shape of the whole world, the kernel's fields included. Bump it, with a
    /// migration, whenever that shape changes.
    const SCHEMA_VERSION: u32;

    /// Mixed into the hash of every table that has rows, so two games' hashes cannot be confused. Part of
    /// every recorded hash: never change it for a released game.
    const HASH_DOMAIN: &'static str;

    /// The `format` text of the game's replay logs.
    const REPLAY_FORMAT: &'static str;

    /// The version of the game's replay logs. A log of another version is refused.
    const REPLAY_VERSION: u32;

    /// The name of the set of systems a run uses, recorded in its replay log.
    const PROFILE: &'static str;

    /// The entity kinds of the game.
    fn kinds() -> &'static KindSet;

    /// The named random streams of the game.
    fn streams() -> &'static StreamSet;

    /// The slots of a tick, in run order. Their names and positions are what packs and traces refer to.
    fn slots() -> &'static SlotSet;

    /// The built-in system of `slot`, and how often it runs. [`crate::pipeline::Idle`] for a slot that is only
    /// an anchor.
    fn system(slot: Slot, registries: &Self::Registries) -> (Cadence, Box<dyn System<Self>>);

    /// The pipeline of the runs recorded under this profile name, or `None` if there is no such profile.
    fn pipeline(profile: &str) -> Option<Pipeline<Self>> {
        (profile == Self::PROFILE).then(Pipeline::new)
    }

    /// Adapts a pipeline to loaded content. Called once, before the first tick.
    fn install_content(_pipeline: &mut Pipeline<Self>, _content: &Arc<Self::Content>) {}

    /// Called for every event a system emits, as it is emitted (Playground writes its town journal here).
    fn on_event(_world: &mut World<Self>, _event: &Event) {}

    /// What is wrong with these events. Debug builds ask after every step and stop on a problem.
    fn check_events(_events: &[Event]) -> Vec<String> {
        Vec::new()
    }

    /// The places where the game asks packs for a value.
    fn hook_points() -> &'static [HookPoint] {
        &[]
    }
}

/// The loaded content of a game, as far as the kernel needs to know it.
pub trait GameContent: Send + Sync + 'static {
    /// The packs it was built from, in load order. A replay log records them and refuses other content.
    fn content_refs(&self) -> Vec<ContentRefRecord>;
}

impl GameContent for () {
    fn content_refs(&self) -> Vec<ContentRefRecord> {
        Vec::new()
    }
}

/// The part of a world that belongs to the game: its settings and its tables.
///
/// [`StateModule::tables`] is the only description of what is saved and hashed. The canonical form, the hash of
/// each table and the hash of each row are all derived from it, so they cannot disagree.
pub trait StateModule:
    Clone + fmt::Debug + Default + PartialEq + Eq + Send + Sync + 'static
{
    /// Every authoritative table with its name. The names must be the same for every value, because the names
    /// of the default state say which fields a save may have. Derived data (caches, indices) is left out.
    /// The order does not matter: hashes and saves are sorted by name.
    fn tables(&self) -> Vec<(&'static str, StateTable<'_>)>;

    /// Decodes the tables from a saved world. `r` reads the whole world document; unknown fields have already
    /// been refused.
    fn read(r: &Reader<'_>) -> Result<Self, RestoreError>;

    /// Rebuilds everything derived from the tables. Called after a restore.
    fn rebuild_derived(&mut self) {}

    /// Whether `entity` exists and packs may keep component values on it (`crate::ext`).
    fn accepts_components(&self, _entity: EntityId) -> bool {
        false
    }
}

/// Named rows of a table, in table order.
pub type Rows<'a> = Box<dyn Iterator<Item = (String, &'a dyn ToCanon)> + 'a>;

/// How one table is saved and hashed. Nothing is computed until it is asked for.
pub enum StateTable<'a> {
    /// Saved and hashed as one value.
    Value(&'a dyn ToCanon),
    /// Saved as a map from row name to row, and hashed row by row, so a difference between two worlds can be
    /// traced to the row. Row names must be unique.
    Rows(Rows<'a>),
}

impl<'a> StateTable<'a> {
    /// The rows of an id-keyed table, named by id.
    pub fn of<T: ToCanon>(table: &'a crate::table::Table<T>) -> StateTable<'a> {
        StateTable::Rows(Box::new(
            table
                .iter()
                .map(|(id, row)| (id.to_string(), row as &dyn ToCanon)),
        ))
    }

    /// The canonical form.
    pub fn into_canon(self) -> Canon {
        match self {
            StateTable::Value(v) => v.to_canon(),
            StateTable::Rows(rows) => {
                Canon::Map(rows.map(|(name, row)| (name, row.to_canon())).collect())
            }
        }
    }
}

/// Why a game's declaration is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeclarationError {
    BlankHashDomain,
    BlankTable,
    DuplicateTable(&'static str),
    /// The kernel already saves a field of this name.
    ReservedTable(&'static str),
    /// A run needs at least one slot.
    NoSlots,
    /// Replay logs could not be told apart from another game's, or not be replayed.
    BadReplay(&'static str),
    /// A boundary without a name, or with one that means something else already.
    BadBoundary(&'static str),
    DuplicateBoundary(&'static str),
    /// The checkpoint, or the cadence of a built-in system, is not a boundary of the game's calendar.
    UnknownBoundary(&'static str),
}

impl fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeclarationError::BlankHashDomain => f.write_str("the hash domain is empty"),
            DeclarationError::BlankTable => f.write_str("a table has no name"),
            DeclarationError::DuplicateTable(t) => write!(f, "table '{t}' is declared twice"),
            DeclarationError::ReservedTable(t) => {
                write!(f, "table '{t}' has the name of a kernel field")
            }
            DeclarationError::NoSlots => f.write_str("the game has no slots"),
            DeclarationError::BadReplay(why) => write!(f, "replay logs: {why}"),
            DeclarationError::BadBoundary(b) => write!(f, "a boundary cannot be named '{b}'"),
            DeclarationError::DuplicateBoundary(b) => {
                write!(f, "boundary '{b}' is declared twice")
            }
            DeclarationError::UnknownBoundary(b) => {
                write!(f, "the calendar has no boundary '{b}'")
            }
        }
    }
}

impl std::error::Error for DeclarationError {}

/// Checks what the type system cannot: that the table names of `G` are usable, that a tick has slots, that a
/// recorded run can be replayed, and that no built-in system waits for a boundary the calendar does not have.
/// Every game calls this from a test. (Kinds, streams and slots are checked when
/// their sets are built.)
pub fn check_declaration<G: Game>() -> Result<(), DeclarationError> {
    if G::HASH_DOMAIN.is_empty() {
        return Err(DeclarationError::BlankHashDomain);
    }
    if G::slots().is_empty() {
        return Err(DeclarationError::NoSlots);
    }
    if G::REPLAY_FORMAT.is_empty() {
        return Err(DeclarationError::BadReplay("the format has no name"));
    }
    if G::pipeline(G::PROFILE).is_none() {
        return Err(DeclarationError::BadReplay(
            "the recorded profile has no pipeline",
        ));
    }
    check_calendar::<G>()?;
    let mut seen = BTreeSet::new();
    for (name, _) in G::State::default().tables() {
        if name.is_empty() {
            return Err(DeclarationError::BlankTable);
        }
        if KERNEL_FIELDS.contains(&name) {
            return Err(DeclarationError::ReservedTable(name));
        }
        if !seen.insert(name) {
            return Err(DeclarationError::DuplicateTable(name));
        }
    }
    Ok(())
}

fn check_calendar<G: Game>() -> Result<(), DeclarationError> {
    let mut names = BTreeSet::new();
    for name in G::Calendar::BOUNDARIES.iter().map(|b| b.name()) {
        if name.is_empty() || RESERVED_NAMES.contains(&name) {
            return Err(DeclarationError::BadBoundary(name));
        }
        if !names.insert(name) {
            return Err(DeclarationError::DuplicateBoundary(name));
        }
    }
    let registries = G::Registries::default();
    let built_in = G::slots().iter().map(|slot| G::system(slot, &registries).0);
    let unknown = std::iter::once(Cadence::At(G::Calendar::CHECKPOINT))
        .chain(built_in)
        .find_map(Cadence::unknown_boundary::<G>);
    match unknown {
        Some(b) => Err(DeclarationError::UnknownBoundary(b.name())),
        None => Ok(()),
    }
}
