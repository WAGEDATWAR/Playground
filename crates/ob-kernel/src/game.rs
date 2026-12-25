//! What a game tells the kernel about itself (Oberon step X4, D-105, ED-020).
//!
//! A game implements [`Game`] once, on a marker type, and [`StateModule`] on the struct that holds its tables.
//! Everything the kernel does with a world (canonical form, hashes, restore, pack components) is then written
//! once, in [`crate::world`], for every game. The generics are static: a game pays nothing at run time for the
//! kernel not knowing its types.
//!
//! The trait holds what X4 needs. Commands, services, slots and systems join it with the generic tick (X5) and
//! the calendar with X6.

use crate::canon::{Canon, ToCanon};
use crate::id::{EntityId, KindSet};
use crate::read::Reader;
use crate::rng::StreamSet;
use crate::world::{RestoreError, KERNEL_FIELDS};
use std::collections::BTreeSet;
use std::fmt;

/// One game on the kernel. Implement it on an empty marker type (`pub struct MyGame;`).
pub trait Game: Copy + fmt::Debug + Eq + 'static {
    /// The game's own tables.
    type State: StateModule;

    /// The version of the saved shape of the whole world, the kernel's fields included. Bump it, with a
    /// migration, whenever that shape changes.
    const SCHEMA_VERSION: u32;

    /// Mixed into the hash of every table that has rows, so two games' hashes cannot be confused. Part of
    /// every recorded hash: never change it for a released game.
    const HASH_DOMAIN: &'static str;

    /// The entity kinds of the game.
    fn kinds() -> &'static KindSet;

    /// The named random streams of the game.
    fn streams() -> &'static StreamSet;
}

/// The part of a world that belongs to the game: its settings and its tables.
///
/// [`StateModule::tables`] is the only description of what is saved and hashed. The canonical form, the hash of
/// each table and the hash of each row are all derived from it, so they cannot disagree.
pub trait StateModule: Clone + fmt::Debug + Default + PartialEq + Eq {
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
        }
    }
}

impl std::error::Error for DeclarationError {}

/// Checks what the type system cannot: that the table names of `G` are usable. Every game calls this from a
/// test. (Kinds and streams are checked when their sets are built.)
pub fn check_declaration<G: Game>() -> Result<(), DeclarationError> {
    if G::HASH_DOMAIN.is_empty() {
        return Err(DeclarationError::BlankHashDomain);
    }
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
