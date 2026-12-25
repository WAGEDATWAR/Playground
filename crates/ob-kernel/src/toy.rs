//! A tiny game for the kernel's own tests: ponds with fish in them, and the weather. It shares nothing with
//! Playground, so whatever compiles against it needs no Playground type.

use crate::canon::{Canon, ToCanon};
use crate::game::{Game, StateModule, StateTable};
use crate::id::{EntityId, KindId, KindSet};
use crate::read::{ReadError, Reader};
use crate::rng::{StreamId, StreamSet};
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

impl Game for Ponds {
    type State = PondState;
    const SCHEMA_VERSION: u32 = 7;
    const HASH_DOMAIN: &'static str = "ponds-v1";

    fn kinds() -> &'static KindSet {
        static SET: OnceLock<KindSet> = OnceLock::new();
        SET.get_or_init(|| KindSet::new([POND, FISH]).unwrap())
    }

    fn streams() -> &'static StreamSet {
        static SET: OnceLock<StreamSet> = OnceLock::new();
        SET.get_or_init(|| StreamSet::new([RIPPLES]).unwrap())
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
