//! `World<G>` (Blueprint §4.5): the kernel's own state plus the tables of the game `G`.
//!
//! Every table has a canonical form, and the state hash is the combination of per-table hashes, so a
//! divergence between two runs can be localized to the first table that differs, and in a table with rows to
//! the row. The kernel's fields sit directly on the world (`world.clock`); the game's tables are in
//! `world.game`, so a system can borrow both at once.

use crate::canon::{Canon, ToCanon};
use crate::ext::ExtStore;
use crate::game::{Game, StateModule, StateTable};
use crate::hash::{combine_row_hashes, combine_table_hashes, hash_value, StateHash};
use crate::id::{EntityId, IdCounters};
use crate::read::{ReadError, Reader};
use crate::rng::Seed;
use crate::table::Table;
use crate::tick::Clock;
use std::collections::BTreeMap;
use std::fmt;

/// The fields of a saved world that belong to the kernel. A game's tables may not use these names.
pub const KERNEL_FIELDS: [&str; 6] = [
    "schema",
    "meta",
    "clock",
    "id_counters",
    "rng_counters",
    "ext",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldMeta {
    pub name: String,
    /// The text the player typed (or was generated); the numeric seed derives from it.
    pub seed_text: String,
}

impl ToCanon for WorldMeta {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("name", self.name.to_canon()),
            ("seed_text", self.seed_text.to_canon()),
        ])
    }
}

/// Everything that is saved and hashed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct World<G: Game> {
    pub schema: u32,
    pub meta: WorldMeta,
    pub clock: Clock,
    pub id_counters: IdCounters,
    /// Sequentially consumed RNG streams: stream name -> next counter (§5.1).
    pub rng_counters: BTreeMap<String, u32>,
    /// Pack-defined component values and pack health (empty without packs, and then not hashed).
    pub ext: ExtStore,
    /// The game's settings and tables.
    pub game: G::State,
}

impl<G: Game> World<G> {
    pub fn new(name: impl Into<String>, seed_text: impl Into<String>) -> World<G> {
        World {
            schema: G::SCHEMA_VERSION,
            meta: WorldMeta {
                name: name.into(),
                seed_text: seed_text.into(),
            },
            clock: Clock::new(),
            id_counters: IdCounters::new(),
            rng_counters: BTreeMap::new(),
            ext: ExtStore::new(),
            game: G::State::default(),
        }
    }

    /// The numeric world seed.
    pub fn seed(&self) -> Seed {
        Seed::from_text(&self.meta.seed_text)
    }

    /// Takes the next counter for a sequentially consumed stream, or `None` if it is exhausted.
    pub fn next_stream_counter(&mut self, stream: &str) -> Option<u32> {
        let slot = self.rng_counters.entry(stream.to_owned()).or_insert(0);
        let current = *slot;
        *slot = slot.checked_add(1)?;
        Some(current)
    }

    /// Rebuilds everything derived from authoritative state.
    pub fn rebuild_derived(&mut self) {
        self.game.rebuild_derived();
    }

    /// The names of the game's own tables, in name order.
    pub fn game_tables(&self) -> Vec<&'static str> {
        let mut names: Vec<_> = self.game.tables().into_iter().map(|(n, _)| n).collect();
        names.sort_unstable();
        names
    }

    /// Per-row hashes of a table, in table order, or `None` for a table that has no rows (S-023).
    pub fn row_hashes(&self, table: &str) -> Option<Vec<(String, StateHash)>> {
        if table == "ext" {
            return (!self.ext.is_empty()).then(|| self.ext.row_hashes());
        }
        match self.game.tables().into_iter().find(|(n, _)| *n == table) {
            Some((_, StateTable::Rows(rows))) => {
                Some(rows.map(|(name, row)| (name, hash_value(row))).collect())
            }
            _ => None,
        }
    }

    /// Per-table hashes in name order. Tables with rows hash as the combination of their rows.
    pub fn table_hashes(&self) -> Vec<(&'static str, StateHash)> {
        let mut tables = vec![
            ("clock", hash_value(&self.clock)),
            ("id_counters", hash_value(&self.id_counters)),
            ("meta", hash_value(&self.meta)),
            ("rng_counters", hash_value(&self.rng_counters)),
        ];
        // Extension data joins the hash only when there is some, so worlds without packs keep their hashes.
        if !self.ext.is_empty() {
            tables.push((
                "ext",
                combine_row_hashes(G::HASH_DOMAIN, &self.ext.row_hashes()),
            ));
        }
        for (name, table) in self.game.tables() {
            let hash = match table {
                StateTable::Value(v) => hash_value(v),
                StateTable::Rows(rows) => {
                    let rows: Vec<_> = rows.map(|(name, row)| (name, hash_value(row))).collect();
                    combine_row_hashes(G::HASH_DOMAIN, &rows)
                }
            };
            tables.push((name, hash));
        }
        tables.sort_by_key(|(name, _)| *name);
        tables
    }

    /// The combined state hash (Blueprint §5.4).
    pub fn state_hash(&self) -> StateHash {
        combine_table_hashes(self.table_hashes())
    }

    /// Decodes a world from its canonical form and rebuilds derived state. Unknown fields, bad ranges,
    /// inconsistent tables and wrong schemas are refused with a path to the problem; the caller (the
    /// persistence layer) runs migrations first and the game's own validation afterwards.
    pub fn from_canon(c: &Canon) -> Result<World<G>, RestoreError> {
        let r = Reader::new(c, "");
        let mut fields = KERNEL_FIELDS.to_vec();
        fields.extend(G::State::default().tables().iter().map(|(name, _)| *name));
        r.only(&fields)?;
        let found = r.child("schema")?.reader().u32()?;
        if found != G::SCHEMA_VERSION {
            return Err(RestoreError::Schema {
                found,
                expected: G::SCHEMA_VERSION,
            });
        }
        let meta_c = r.child("meta")?;
        let meta_r = meta_c.reader();
        meta_r.only(&["name", "seed_text"])?;
        let meta = WorldMeta {
            name: meta_r.child("name")?.reader().str()?.to_owned(),
            seed_text: meta_r.child("seed_text")?.reader().str()?.to_owned(),
        };
        let clock_c = r.child("clock")?;
        clock_c.reader().only(&["tick"])?;
        let clock = Clock::from_tick(clock_c.reader().child("tick")?.reader().u64()?);
        let mut rng_counters = BTreeMap::new();
        for (name, child) in r.child("rng_counters")?.reader().entries()? {
            rng_counters.insert(name, child.reader().u32()?);
        }
        let mut world = World {
            schema: found,
            meta,
            clock,
            id_counters: IdCounters::from_reader(G::kinds(), r.child("id_counters")?.reader())?,
            rng_counters,
            ext: match r.maybe("ext")? {
                Some(c) => ExtStore::from_reader(G::kinds(), c.reader())?,
                None => ExtStore::new(),
            },
            game: G::State::read(&r)?,
        };
        world.rebuild_derived();
        Ok(world)
    }
}

impl<G: Game> ToCanon for World<G> {
    /// The authoritative state. Derived data is not one of the game's tables, so it is absent.
    fn to_canon(&self) -> Canon {
        let mut doc: BTreeMap<String, Canon> = self
            .game
            .tables()
            .into_iter()
            .map(|(name, table)| (name.to_owned(), table.into_canon()))
            .collect();
        doc.insert("schema".to_owned(), self.schema.to_canon());
        doc.insert("meta".to_owned(), self.meta.to_canon());
        doc.insert("clock".to_owned(), self.clock.to_canon());
        doc.insert("id_counters".to_owned(), self.id_counters.to_canon());
        doc.insert("rng_counters".to_owned(), self.rng_counters.to_canon());
        if !self.ext.is_empty() {
            doc.insert("ext".to_owned(), self.ext.to_canon());
        }
        Canon::Map(doc)
    }
}

/// The entities whose rows differ between two worlds in `table`: present in only one, or different in
/// both. Empty for tables without rows or when the table is identical.
pub fn differing_rows<G: Game>(a: &World<G>, b: &World<G>, table: &str) -> Vec<String> {
    let (Some(ra), Some(rb)) = (a.row_hashes(table), b.row_hashes(table)) else {
        return Vec::new();
    };
    let mb: BTreeMap<&String, &StateHash> = rb.iter().map(|(k, h)| (k, h)).collect();
    let ma: BTreeMap<&String, &StateHash> = ra.iter().map(|(k, h)| (k, h)).collect();
    let mut out: Vec<String> = ra
        .iter()
        .filter(|(k, h)| mb.get(k) != Some(&h))
        .map(|(k, _)| k.clone())
        .collect();
    out.extend(
        rb.iter()
            .filter(|(k, _)| !ma.contains_key(k))
            .map(|(k, _)| k.clone()),
    );
    out.sort();
    out
}

/// Why a saved world could not be restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// The save was written by a different schema than this build reads (migrate it first).
    Schema {
        found: u32,
        expected: u32,
    },
    Read(ReadError),
    /// A table key does not match the id inside the row.
    KeyMismatch {
        table: &'static str,
        key: String,
    },
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::Schema { found, expected } => write!(
                f,
                "save schema {found} cannot be read directly (this build reads {expected})"
            ),
            RestoreError::Read(e) => write!(f, "{e}"),
            RestoreError::KeyMismatch { table, key } => {
                write!(f, "{table}: key '{key}' does not match the row's id")
            }
        }
    }
}

impl std::error::Error for RestoreError {}

impl From<ReadError> for RestoreError {
    fn from(e: ReadError) -> Self {
        RestoreError::Read(e)
    }
}

/// Decodes an id-keyed table of the world document `r`, checking that every key is the id inside its row. For
/// [`StateModule::read`].
pub fn read_table<T>(
    r: &Reader<'_>,
    name: &'static str,
    decode: impl Fn(Reader<'_>) -> Result<T, ReadError>,
    id_of: impl Fn(&T) -> EntityId,
) -> Result<Table<T>, RestoreError> {
    let mut table = Table::new();
    for (key, child) in r.child(name)?.reader().entries()? {
        let row = decode(child.reader())?;
        if id_of(&row).to_string() != key {
            return Err(RestoreError::KeyMismatch { table: name, key });
        }
        // Keys are unique in an object, so the row ids are too.
        let _ = table.insert(id_of(&row), row);
    }
    Ok(table)
}

#[cfg(test)]
mod tests;
