//! Playground's world (Blueprint §4.5): its settings and tables, declared on the kernel's [`World`].
//!
//! The kernel owns the clock, the id and random counters, the pack component store, and how a world is
//! hashed, saved and restored. This module says what a town is made of.

use crate::canon::{Canon, ToCanon};
use crate::commands::Command;
use crate::commitment::Commitment;
use crate::content::ContentSet;
use crate::hooks::HookPoint;
use crate::id::{EntityId, IdsExhausted, Kind, KindSet};
use crate::input::SettingChange;
use crate::journal::Journal;
use crate::map::{MapData, MapError, MapKind, MoveCosts, Tile};
use crate::object::ObjectInstance;
use crate::occupancy::{Occupancy, OccupancyError};
use crate::pawn::{Pawn, Position};
use crate::pipeline::{
    self, Cadence, Event, Pipeline, Registries, Services, Slot, SlotSet, System, SystemSlot,
};
use crate::read::Reader;
use crate::replay::{PROFILE_DEV, REPLAY_FORMAT, REPLAY_VERSION};
use crate::rng::{StreamSet, Streams};
use crate::social::{Household, Relationship, Relationships};
use crate::table::Table;
use crate::time::{flags_for, SlotMinutes, TimeFlags};
use crate::town::Town;
pub use ob_kernel::game::{Game, StateModule, StateTable};
use ob_kernel::world::read_table;
pub use ob_kernel::world::{differing_rows, RestoreError, World, WorldMeta};
use std::fmt;
use std::sync::Arc;

/// Bumped whenever the saved shape of `WorldState` changes (migrations hang off this, §13.5).
pub const SCHEMA_VERSION: u32 = 4;

/// Movement tuning (Blueprint §6.3, §7.4). These are world settings, not derived values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementSettings {
    /// Ticks to enter one tile (at least 1). Typical in-town trips should take roughly 5–20 game minutes.
    pub move_ticks_per_tile: u32,
    /// Ticks to wait on an occupied tile before trying a sidestep.
    pub max_wait_ticks: u32,
    /// Re-solves allowed before a route fails with `path_blocked`.
    pub max_repaths: u32,
    /// Node-expansion cap per path request.
    pub path_expansion_cap: u32,
}

impl Default for MovementSettings {
    fn default() -> MovementSettings {
        MovementSettings {
            move_ticks_per_tile: 2,
            max_wait_ticks: 20,
            max_repaths: 3,
            path_expansion_cap: 20_000,
        }
    }
}

/// The world's tone preset (Design Document section 9): how likely serious events are. It never changes what an
/// event does, only how often it happens, and it is separate from the graphic-content filter, which is a
/// device setting and only changes how things are described and drawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum TonePreset {
    Cozy,
    #[default]
    Standard,
    Mature,
}

impl TonePreset {
    pub const ALL: [TonePreset; 3] = [TonePreset::Cozy, TonePreset::Standard, TonePreset::Mature];

    pub const fn name(self) -> &'static str {
        match self {
            TonePreset::Cozy => "cozy",
            TonePreset::Standard => "standard",
            TonePreset::Mature => "mature",
        }
    }

    pub fn parse(s: &str) -> Option<TonePreset> {
        TonePreset::ALL.into_iter().find(|t| t.name() == s)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldSettings {
    pub slot_minutes: SlotMinutes,
    pub movement: MovementSettings,
    pub tone: TonePreset,
}

impl Default for WorldSettings {
    fn default() -> Self {
        WorldSettings {
            slot_minutes: SlotMinutes::DEFAULT,
            movement: MovementSettings::default(),
            tone: TonePreset::Standard,
        }
    }
}

/// DEFERRED: DF-007 (see docs/DEFERRALS.md): the determinism tests use this table as their stand-in for drifted state; game worlds never change it.
/// **Dev scaffolding.** A tiny piece of state mutated by the dev systems and the `DevNudge` command
/// so replay, hashing and snapshot tests are meaningful before real simulation systems exist.
/// Kept on purpose as a test fixture (D-084).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub value: i64,
    pub minutes: u64,
    pub days: u64,
}

/// Why a world mutation was refused. A refused mutation changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldError {
    Map(MapError),
    Ids(IdsExhausted),
    Occupancy(OccupancyError),
    UnknownMap(EntityId),
    UnknownPawn(EntityId),
    /// The tile cannot be stood on (blocked, impassable terrain or out of bounds).
    NotPassable(Tile),
    BadName(String),
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorldError::Map(e) => e.fmt(f),
            WorldError::Ids(e) => e.fmt(f),
            WorldError::Occupancy(e) => e.fmt(f),
            WorldError::UnknownMap(m) => write!(f, "no map {m}"),
            WorldError::UnknownPawn(p) => write!(f, "no pawn {p}"),
            WorldError::NotPassable(t) => write!(f, "tile {t} cannot be stood on"),
            WorldError::BadName(n) => write!(
                f,
                "'{n}' is not a valid name (1-32 characters, no control characters)"
            ),
        }
    }
}

impl std::error::Error for WorldError {}

impl From<MapError> for WorldError {
    fn from(e: MapError) -> Self {
        WorldError::Map(e)
    }
}

impl From<IdsExhausted> for WorldError {
    fn from(e: IdsExhausted) -> Self {
        WorldError::Ids(e)
    }
}

impl From<OccupancyError> for WorldError {
    fn from(e: OccupancyError) -> Self {
        WorldError::Occupancy(e)
    }
}

/// Playground, as the kernel sees it (Oberon steps X4 and X5, D-105, D-106).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Playground;

impl Game for Playground {
    type State = PlaygroundState;
    type Command = Command;
    type Setting = SettingChange;
    type Content = ContentSet;
    type Services = Services;
    type Registries = Registries;
    type Flags = TimeFlags;
    type Cadence = Cadence;
    const SCHEMA_VERSION: u32 = SCHEMA_VERSION;
    const HASH_DOMAIN: &'static str = "pg-rows-v1";
    const REPLAY_FORMAT: &'static str = REPLAY_FORMAT;
    const REPLAY_VERSION: u32 = REPLAY_VERSION;
    const PROFILE: &'static str = PROFILE_DEV;

    fn kinds() -> &'static KindSet {
        Kind::set()
    }

    fn streams() -> &'static StreamSet {
        Streams::set()
    }

    fn slots() -> &'static SlotSet {
        SystemSlot::slot_set()
    }

    fn system(slot: Slot, registries: &Registries) -> (Cadence, Box<dyn System<Playground>>) {
        pipeline::default_system(slot, registries)
    }

    fn pipeline(profile: &str) -> Option<Pipeline> {
        (profile == PROFILE_DEV).then(|| {
            let mut p = Pipeline::new();
            crate::dev::install(&mut p);
            p
        })
    }

    fn install_content(pipeline: &mut Pipeline, content: &Arc<ContentSet>) {
        // Content with game data brings the needs and mood systems (replacing the scaffolding probe). A game
        // world then runs the real systems only: the scaffolding day counter, which changed saved state and
        // emitted a developer event, is taken out (DF-001, D-084).
        if !content.game().is_empty() {
            crate::life::install(pipeline, Arc::new(content.game().clone()));
            pipeline.remove_extension("dev.day");
        }
    }

    fn flags(world: &WorldState) -> TimeFlags {
        flags_for(world.clock.tick(), world.game.settings.slot_minutes)
    }

    fn due(cadence: Cadence, flags: &TimeFlags) -> bool {
        cadence.due(flags)
    }

    fn day_begun(flags: &TimeFlags) -> Option<u64> {
        flags.new_day.then_some(flags.day)
    }

    fn on_event(world: &mut WorldState, event: &Event) {
        // The town journal is part of the world: notable events write it as they happen.
        crate::journal::record(world, event);
    }

    fn check_events(events: &[Event]) -> Vec<String> {
        crate::events::catalog().validate_all(events)
    }

    fn hook_points() -> &'static [HookPoint] {
        pg_api::HOOK_POINTS
    }
}

/// The world of a Playground town: the kernel's fields, and [`PlaygroundState`] in `game`.
pub type WorldState = World<Playground>;

/// Playground's settings and tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaygroundState {
    pub settings: WorldSettings,
    pub maps: Table<MapData>,
    pub objects: Table<ObjectInstance>,
    pub pawns: Table<Pawn>,
    pub households: Table<Household>,
    pub relationships: Relationships,
    /// What happened in the town that is worth noticing, newest last (D-058).
    pub journal: Journal,
    pub commitments: Table<Commitment>,
    pub town: Town,
    pub probe: Probe,
    /// Derived from `pawns` and `maps`; never hashed or saved. Rebuilt by
    /// [`StateModule::rebuild_derived`] after loading.
    pub occupancy: Occupancy,
}

impl StateModule for PlaygroundState {
    fn tables(&self) -> Vec<(&'static str, StateTable<'_>)> {
        vec![
            ("commitments", StateTable::of(&self.commitments)),
            ("households", StateTable::of(&self.households)),
            ("journal", StateTable::Value(&self.journal)),
            ("maps", StateTable::of(&self.maps)),
            ("objects", StateTable::of(&self.objects)),
            ("pawns", StateTable::of(&self.pawns)),
            ("probe", StateTable::Value(&self.probe)),
            (
                "relationships",
                StateTable::Rows(Box::new(
                    self.relationships
                        .iter()
                        .map(|r| (r.key.text(), r as &dyn ToCanon)),
                )),
            ),
            ("settings", StateTable::Value(&self.settings)),
            ("town", StateTable::Value(&self.town)),
        ]
    }

    fn read(r: &Reader<'_>) -> Result<PlaygroundState, RestoreError> {
        let settings_c = r.child("settings")?;
        let s = settings_c.reader();
        s.only(&["movement", "slot_minutes", "tone"])?;
        let m_c = s.child("movement")?;
        let m = m_c.reader();
        m.only(&[
            "max_repaths",
            "max_wait_ticks",
            "move_ticks_per_tile",
            "path_expansion_cap",
        ])?;
        let slot_c = s.child("slot_minutes")?;
        let tone_c = s.child("tone")?;
        let settings = WorldSettings {
            tone: TonePreset::parse(tone_c.reader().str()?)
                .ok_or_else(|| tone_c.reader().err("expected cozy, standard or mature"))?,
            slot_minutes: SlotMinutes::new(slot_c.reader().u32()?)
                .map_err(|e| slot_c.reader().err(e.to_string()))?,
            movement: MovementSettings {
                max_repaths: m.child("max_repaths")?.reader().u32()?,
                max_wait_ticks: m.child("max_wait_ticks")?.reader().u32()?,
                move_ticks_per_tile: m.child("move_ticks_per_tile")?.reader().u32()?,
                path_expansion_cap: m.child("path_expansion_cap")?.reader().u32()?,
            },
        };
        let probe_c = r.child("probe")?;
        let p = probe_c.reader();
        p.only(&["days", "minutes", "value"])?;
        let probe = Probe {
            days: p.child("days")?.reader().u64()?,
            minutes: p.child("minutes")?.reader().u64()?,
            value: p.child("value")?.reader().i64()?,
        };
        Ok(PlaygroundState {
            settings,
            maps: read_table(r, "maps", MapData::from_reader, |m| m.id)?,
            objects: read_table(r, "objects", ObjectInstance::from_reader, |o| o.id)?,
            pawns: read_table(r, "pawns", Pawn::from_reader, |p| p.id)?,
            households: read_table(r, "households", Household::from_reader, |h| h.id)?,
            relationships: {
                let mut rels = Relationships::new();
                for (key, child) in r.child("relationships")?.reader().entries()? {
                    let rel = Relationship::from_reader(child.reader())?;
                    if rel.key.text() != key {
                        return Err(RestoreError::KeyMismatch {
                            table: "relationships",
                            key,
                        });
                    }
                    rels.set(rel);
                }
                rels
            },
            journal: match r.maybe("journal")? {
                Some(c) => Journal::from_reader(c.reader())?,
                None => Journal::new(),
            },
            commitments: read_table(r, "commitments", Commitment::from_reader, |c| c.id)?,
            town: Town::from_reader(r.child("town")?.reader())?,
            probe,
            // Rebuilt from the tables by `rebuild_derived`.
            occupancy: Occupancy::new(),
        })
    }

    fn rebuild_derived(&mut self) {
        let mut occ = Occupancy::new();
        for (_, map) in self.maps.iter() {
            occ.add_map(map);
        }
        for (id, pawn) in self.pawns.iter() {
            // A corrupt save could stack pawns; the first (lowest id) keeps the tile, validation reports the rest.
            let _ = occ.place(pawn.position.map, pawn.position.tile, id);
        }
        self.occupancy = occ;
    }

    fn accepts_components(&self, entity: EntityId) -> bool {
        match entity.kind() {
            Kind::Pawn => self.pawns.contains(entity),
            Kind::Object => self.objects.contains(entity),
            Kind::Map => self.maps.contains(entity),
            _ => false,
        }
    }
}

/// Changes to a town that touch both the kernel's id counters and Playground's tables.
pub trait TownWorld {
    /// Creates an empty (all-grass) map and returns its id.
    fn create_map(&mut self, kind: MapKind, w: i32, h: i32) -> Result<EntityId, WorldError>;

    /// Whether a pawn could stand on `tile` of `map` (in bounds, not blocked, passable terrain).
    fn is_passable(&self, map: EntityId, tile: Tile) -> bool;

    /// Creates a pawn standing on `tile`. Refused if the tile is impassable, taken, or the name is invalid.
    fn spawn_pawn(&mut self, name: &str, map: EntityId, tile: Tile)
        -> Result<EntityId, WorldError>;
}

impl TownWorld for WorldState {
    fn create_map(&mut self, kind: MapKind, w: i32, h: i32) -> Result<EntityId, WorldError> {
        // Validate the size before consuming an id.
        MapData::new(EntityId::new(Kind::Map, 0), kind, w, h)?;
        let id = self.id_counters.allocate(Kind::Map)?;
        let map = MapData::new(id, kind, w, h)?;
        self.game.occupancy.add_map(&map);
        // Fresh ids are unique, so this cannot collide.
        let _ = self.game.maps.insert(id, map);
        Ok(id)
    }

    fn is_passable(&self, map: EntityId, tile: Tile) -> bool {
        self.game
            .maps
            .get(map)
            .is_some_and(|m| MoveCosts::default().step_cost(m, tile).is_some())
    }

    fn spawn_pawn(
        &mut self,
        name: &str,
        map: EntityId,
        tile: Tile,
    ) -> Result<EntityId, WorldError> {
        if name.trim().is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control)
        {
            return Err(WorldError::BadName(name.to_owned()));
        }
        if !self.game.maps.contains(map) {
            return Err(WorldError::UnknownMap(map));
        }
        if !self.is_passable(map, tile) {
            return Err(WorldError::NotPassable(tile));
        }
        if let Some(by) = self.game.occupancy.occupant(map, tile) {
            return Err(OccupancyError::Occupied { tile, by }.into());
        }
        let id = self.id_counters.allocate(Kind::Pawn)?;
        self.game.occupancy.place(map, tile, id)?;
        let pawn = Pawn::new(id, name, Position { map, tile });
        let _ = self.game.pawns.insert(id, pawn);
        Ok(id)
    }
}

impl ToCanon for MovementSettings {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("max_repaths", self.max_repaths.to_canon()),
            ("max_wait_ticks", self.max_wait_ticks.to_canon()),
            ("move_ticks_per_tile", self.move_ticks_per_tile.to_canon()),
            ("path_expansion_cap", self.path_expansion_cap.to_canon()),
        ])
    }
}

impl ToCanon for WorldSettings {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("movement", self.movement.to_canon()),
            ("slot_minutes", self.slot_minutes.get().to_canon()),
            ("tone", Canon::str(self.tone.name())),
        ])
    }
}

impl ToCanon for Probe {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("days", self.days.to_canon()),
            ("minutes", self.minutes.to_canon()),
            ("value", self.value.to_canon()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Seed;

    #[test]
    fn identical_worlds_hash_identically_and_any_change_shows() {
        let a = WorldState::new("Town", "seed");
        let mut b = WorldState::new("Town", "seed");
        assert_eq!(a.state_hash(), b.state_hash());
        b.game.probe.value = 1;
        assert_ne!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn the_table_hash_localizes_a_change() {
        let a = WorldState::new("Town", "seed");
        let mut b = a.clone();
        b.game.settings.slot_minutes = SlotMinutes::new(60).unwrap();
        let diff: Vec<_> = a
            .table_hashes()
            .into_iter()
            .zip(b.table_hashes())
            .filter(|(x, y)| x.1 != y.1)
            .map(|(x, _)| x.0)
            .collect();
        assert_eq!(diff, vec!["settings"]);
    }

    #[test]
    fn seed_comes_from_the_text() {
        assert_eq!(WorldState::new("a", "x").seed(), Seed::from_text("x"));
        assert_ne!(
            WorldState::new("a", "x").seed(),
            WorldState::new("a", "y").seed()
        );
    }

    /// What every recorded hash and save was made with: a change here breaks them all.
    #[test]
    fn the_declaration_to_the_kernel_is_pinned() {
        assert_eq!(ob_kernel::game::check_declaration::<Playground>(), Ok(()));
        assert_eq!(Playground::HASH_DOMAIN, "pg-rows-v1");
        assert_eq!(Playground::SCHEMA_VERSION, 4);
        let names: Vec<_> = WorldState::new("Town", "seed")
            .table_hashes()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "clock",
                "commitments",
                "households",
                "id_counters",
                "journal",
                "maps",
                "meta",
                "objects",
                "pawns",
                "probe",
                "relationships",
                "rng_counters",
                "settings",
                "town",
            ]
        );
    }

    #[test]
    fn canonical_form_is_stable() {
        let w = WorldState::new("Town", "seed");
        assert_eq!(
            w.to_canon().to_canonical_string(),
            r#"{"clock":{"tick":0},"commitments":{},"households":{},"id_counters":{},"journal":[],"maps":{},"meta":{"name":"Town","seed_text":"seed"},"objects":{},"pawns":{},"probe":{"days":0,"minutes":0,"value":0},"relationships":{},"rng_counters":{},"schema":4,"settings":{"movement":{"max_repaths":3,"max_wait_ticks":20,"move_ticks_per_tile":2,"path_expansion_cap":20000},"slot_minutes":30,"tone":"standard"},"town":{"buildings":[],"districts":[],"gathering":[],"starting_hash":null}}"#
        );
    }

    #[test]
    fn maps_and_pawns_are_created_with_fresh_ids_and_occupancy() {
        let mut w = WorldState::new("Town", "seed");
        let m = w.create_map(MapKind::Overworld, 8, 8).unwrap();
        assert_eq!(m.to_string(), "map_1");
        let p = w.spawn_pawn("Ann", m, Tile::new(2, 3)).unwrap();
        assert_eq!(p.to_string(), "pawn_1");
        assert_eq!(w.game.occupancy.occupant(m, Tile::new(2, 3)), Some(p));
        assert_eq!(w.game.pawns.get(p).unwrap().position.tile, Tile::new(2, 3));
    }

    #[test]
    fn creation_failures_change_nothing_and_do_not_burn_ids() {
        let mut w = WorldState::new("Town", "seed");
        assert!(w.create_map(MapKind::Overworld, 0, 5).is_err());
        let m = w.create_map(MapKind::Overworld, 4, 4).unwrap();
        assert_eq!(m.counter(), 1, "a refused map must not consume an id");
        let before = w.state_hash();
        assert!(matches!(
            w.spawn_pawn("", m, Tile::new(0, 0)),
            Err(WorldError::BadName(_))
        ));
        assert!(matches!(
            w.spawn_pawn("x\ny", m, Tile::new(0, 0)),
            Err(WorldError::BadName(_))
        ));
        assert!(matches!(
            w.spawn_pawn("Ann", m, Tile::new(9, 9)),
            Err(WorldError::NotPassable(_))
        ));
        assert!(matches!(
            w.spawn_pawn("Ann", EntityId::new(Kind::Map, 7), Tile::new(0, 0)),
            Err(WorldError::UnknownMap(_))
        ));
        w.game
            .maps
            .get_mut(m)
            .unwrap()
            .set_blocked(Tile::new(1, 1), true)
            .unwrap();
        assert!(matches!(
            w.spawn_pawn("Ann", m, Tile::new(1, 1)),
            Err(WorldError::NotPassable(_))
        ));
        let a = w.spawn_pawn("Ann", m, Tile::new(0, 0)).unwrap();
        assert!(matches!(
            w.spawn_pawn("Bob", m, Tile::new(0, 0)),
            Err(WorldError::Occupancy(_))
        ));
        assert_eq!(a.counter(), 1, "failed spawns must not consume pawn ids");
        assert_ne!(before, w.state_hash(), "the successful spawn changed state");
    }

    #[test]
    fn occupancy_is_derived_and_rebuilds_from_the_tables() {
        let mut w = WorldState::new("Town", "seed");
        let m = w.create_map(MapKind::Overworld, 6, 6).unwrap();
        let a = w.spawn_pawn("Ann", m, Tile::new(1, 1)).unwrap();
        let b = w.spawn_pawn("Bob", m, Tile::new(4, 4)).unwrap();
        let hash = w.state_hash();
        let expected = w.game.occupancy.clone();
        w.game.occupancy = Occupancy::new();
        w.rebuild_derived();
        assert_eq!(w.game.occupancy, expected);
        assert_eq!(w.game.occupancy.occupant(m, Tile::new(1, 1)), Some(a));
        assert_eq!(w.game.occupancy.occupant(m, Tile::new(4, 4)), Some(b));
        assert_eq!(w.state_hash(), hash, "occupancy is not part of the hash");
    }

    fn world_with_pawns() -> WorldState {
        let mut w = WorldState::new("Rows", "seed");
        let m = w.create_map(MapKind::Overworld, 8, 8).unwrap();
        for (i, name) in ["Ann", "Bob", "Cy"].iter().enumerate() {
            w.spawn_pawn(name, m, Tile::new(i as i32, 0)).unwrap();
        }
        w
    }

    #[test]
    fn row_hashes_name_the_entity_that_changed() {
        let a = world_with_pawns();
        let mut b = a.clone();
        assert!(differing_rows(&a, &b, "pawns").is_empty());
        assert_eq!(a.state_hash(), b.state_hash());
        let id = EntityId::new(Kind::Pawn, 2);
        b.game.pawns.get_mut(id).unwrap().name = "Robert".into();
        assert_ne!(a.state_hash(), b.state_hash());
        assert_eq!(differing_rows(&a, &b, "pawns"), ["pawn_2"]);
        assert!(differing_rows(&a, &b, "maps").is_empty());
        // Added and removed rows are reported too, in id order.
        b.game.pawns.remove(EntityId::new(Kind::Pawn, 3));
        let m = EntityId::new(Kind::Map, 1);
        b.spawn_pawn("Dee", m, Tile::new(5, 5)).unwrap();
        assert_eq!(
            differing_rows(&a, &b, "pawns"),
            ["pawn_2", "pawn_3", "pawn_4"]
        );
        // Tables without rows have no row hashes.
        assert!(a.row_hashes("clock").is_none() && differing_rows(&a, &b, "clock").is_empty());
        assert_eq!(a.row_hashes("pawns").unwrap().len(), 3);
    }

    #[test]
    fn households_relationships_and_resident_fields_are_hashed_and_localised() {
        use crate::social::{Household, PairKey, Relationship};
        let a = world_with_pawns();
        let mut b = a.clone();
        let (p1, p2) = (EntityId::new(Kind::Pawn, 1), EntityId::new(Kind::Pawn, 2));
        let hh = b.id_counters.allocate(Kind::Household).unwrap();
        b.game
            .households
            .insert(
                hh,
                Household {
                    id: hh,
                    name: "Lee".into(),
                    members: vec![p1, p2],
                    home: None,
                },
            )
            .unwrap();
        let changed = |x: &WorldState, y: &WorldState| -> Vec<&'static str> {
            x.table_hashes()
                .into_iter()
                .zip(y.table_hashes())
                .filter(|(m, n)| m.1 != n.1)
                .map(|(m, _)| m.0)
                .collect()
        };
        assert_eq!(changed(&a, &b), ["households", "id_counters"]);
        assert_eq!(differing_rows(&a, &b, "households"), ["hh_1"]);
        let mut c = b.clone();
        c.game.relationships.set(Relationship {
            key: PairKey::new(p1, p2).unwrap(),
            affinity: 300,
            label: "friendly".into(),
            last_interaction_tick: 0,
            day: 0,
            day_change: 0,
            last_topic: None,
            forgotten: 0,
        });
        assert_eq!(changed(&b, &c), ["relationships"]);
        assert_eq!(differing_rows(&b, &c, "relationships"), ["pawn_1+pawn_2"]);
        // Fields on a pawn change that pawn's row and nothing else.
        let mut d = c.clone();
        d.game.pawns.get_mut(p1).unwrap().mood = "cheerful".into();
        d.game
            .pawns
            .get_mut(p1)
            .unwrap()
            .needs
            .insert("hunger".into(), 640);
        assert_eq!(changed(&c, &d), ["pawns"]);
        assert_eq!(differing_rows(&c, &d, "pawns"), ["pawn_1"]);
        // And all of it survives a save and load.
        let back = WorldState::from_canon(
            &crate::canon::json::parse(&d.to_canon().to_canonical_string()).unwrap(),
        )
        .unwrap();
        assert_eq!(back.state_hash(), d.state_hash());
        assert_eq!(back.game.households.len(), 1);
    }

    #[test]
    fn a_relationship_row_under_the_wrong_key_is_refused_on_load() {
        let mut w = world_with_pawns();
        w.game.relationships.set(crate::social::Relationship {
            key: crate::social::PairKey::new(
                EntityId::new(Kind::Pawn, 1),
                EntityId::new(Kind::Pawn, 2),
            )
            .unwrap(),
            affinity: 0,
            label: "stranger".into(),
            last_interaction_tick: 0,
            day: 0,
            day_change: 0,
            last_topic: None,
            forgotten: 0,
        });
        let text = w
            .to_canon()
            .to_canonical_string()
            .replace("\"pawn_1+pawn_2\":{", "\"pawn_1+pawn_3\":{");
        let err = WorldState::from_canon(&crate::canon::json::parse(&text).unwrap()).unwrap_err();
        assert!(
            matches!(
                err,
                RestoreError::KeyMismatch {
                    table: "relationships",
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn a_table_hash_depends_on_its_rows_and_their_ids_not_on_incidental_order() {
        let a = world_with_pawns();
        let b = world_with_pawns();
        assert_eq!(a.table_hashes(), b.table_hashes());
        // Renaming an id (same content) changes the table hash.
        let mut c = a.clone();
        let row = c.game.pawns.remove(EntityId::new(Kind::Pawn, 1)).unwrap();
        let mut moved = row.clone();
        moved.id = EntityId::new(Kind::Pawn, 9);
        c.game.pawns.insert(moved.id, moved).unwrap();
        assert_ne!(
            a.table_hashes().iter().find(|(n, _)| *n == "pawns"),
            c.table_hashes().iter().find(|(n, _)| *n == "pawns")
        );
    }
}
