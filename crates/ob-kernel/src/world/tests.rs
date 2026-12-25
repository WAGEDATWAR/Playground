use super::*;
use crate::ext::{apply_set_field, ComponentDef, ExtError, ExtSchemas, FieldDef};
use crate::game::{check_declaration, DeclarationError};
use crate::hash::hash_canon;
use crate::id::KindSet;
use crate::input::NoInput;
use crate::pipeline::{Idle, System};
use crate::rng::StreamSet;
use crate::slot::{Slot, SlotSet};
use crate::toy::{pond, PondWorld, Ponds, FISH, POND};

fn schemas() -> ExtSchemas {
    let mut s = ExtSchemas::new();
    s.register(ComponentDef {
        name: "koi.colour".into(),
        pack: "koi".into(),
        applies_to: vec![FISH],
        fields: vec![FieldDef {
            name: "hue".into(),
            min: 0,
            max: 359,
            default: 0,
        }],
        version: 1,
    })
    .unwrap();
    s
}

fn names(w: &PondWorld) -> Vec<&'static str> {
    w.table_hashes().into_iter().map(|(n, _)| n).collect()
}

#[test]
fn a_world_is_saved_as_the_kernel_fields_and_the_tables_of_the_game() {
    assert_eq!(
        pond(&[250]).to_canon().to_canonical_string(),
        r#"{"clock":{"tick":0},"fish":{"fish_1":{"grams":250,"id":"fish_1"}},"id_counters":{"fish":2},"meta":{"name":"Pond","seed_text":"seed"},"rain":0,"rng_counters":{},"schema":7}"#
    );
}

#[test]
fn table_hashes_are_sorted_and_agree_with_the_canonical_form() {
    let w = pond(&[250, 90]);
    assert_eq!(
        names(&w),
        [
            "clock",
            "fish",
            "id_counters",
            "meta",
            "rain",
            "rng_counters"
        ]
    );
    let doc = w.to_canon();
    let hash = |t: &str| {
        w.table_hashes()
            .into_iter()
            .find(|(n, _)| *n == t)
            .unwrap()
            .1
    };
    assert_eq!(hash("rain"), hash_canon(doc.get("rain").unwrap()));
    let rows = w.row_hashes("fish").unwrap();
    assert_eq!(rows.len(), 2);
    for (name, h) in &rows {
        assert_eq!(*h, hash_canon(doc.get("fish").unwrap().get(name).unwrap()));
    }
    assert_eq!(hash("fish"), combine_row_hashes("ponds-v1", &rows));
    assert!(w.row_hashes("rain").is_none(), "a value has no rows");
    assert!(w.row_hashes("nothing").is_none());
}

#[test]
fn a_world_restores_with_its_derived_state() {
    let mut w = pond(&[250, 90]);
    w.clock.advance().unwrap();
    w.next_stream_counter("water.ripples").unwrap();
    apply_set_field(
        &mut w,
        &schemas(),
        "koi",
        crate::id::EntityId::new(FISH, 1),
        "koi.colour",
        "hue",
        30,
    )
    .unwrap();
    let back = PondWorld::from_canon(&w.to_canon()).unwrap();
    assert_eq!(back, w);
    assert_eq!(back.game.total, 340);
    assert_eq!(back.state_hash(), w.state_hash());
}

#[test]
fn derived_state_is_not_hashed_or_saved() {
    let mut w = pond(&[250]);
    let (hash, doc) = (w.state_hash(), w.to_canon());
    w.game.total = -1;
    assert_eq!((w.state_hash(), w.to_canon()), (hash, doc));
}

#[test]
fn bad_worlds_are_refused_with_the_place() {
    let edit = |f: &dyn Fn(&mut BTreeMap<String, Canon>)| {
        let Canon::Map(mut m) = pond(&[250]).to_canon() else {
            unreachable!()
        };
        f(&mut m);
        PondWorld::from_canon(&Canon::Map(m))
            .unwrap_err()
            .to_string()
    };
    let unknown = edit(&|m| {
        m.insert("pawns".into(), Canon::map([("x", Canon::Int(1))]));
    });
    assert!(unknown.contains("unknown field 'pawns'"), "{unknown}");
    let missing = edit(&|m| {
        m.remove("rain");
    });
    assert!(missing.contains("rain"), "{missing}");
    let schema = edit(&|m| {
        m.insert("schema".into(), Canon::Int(6));
    });
    assert!(schema.contains("reads 7"), "{schema}");
    let key = edit(&|m| {
        let row = Canon::map([("grams", Canon::Int(1)), ("id", Canon::str("fish_2"))]);
        m.insert("fish".into(), Canon::map([("fish_1", row)]));
    });
    assert!(key.contains("fish: key 'fish_1'"), "{key}");
    let kind = edit(&|m| {
        m.insert("id_counters".into(), Canon::map([("pawn", Canon::Int(3))]));
    });
    assert!(kind.contains("unknown id kind 'pawn'"), "{kind}");
}

#[test]
fn differing_rows_name_changed_added_and_removed_rows() {
    let a = pond(&[1, 2]);
    let mut b = pond(&[1, 5, 9]);
    assert_eq!(differing_rows(&a, &b, "fish"), ["fish_2", "fish_3"]);
    b.game.fish.remove(crate::id::EntityId::new(FISH, 1));
    assert_eq!(
        differing_rows(&a, &b, "fish"),
        ["fish_1", "fish_2", "fish_3"]
    );
    assert!(differing_rows(&a, &b, "rain").is_empty());
}

#[test]
fn pack_components_go_only_on_entities_the_game_allows() {
    let mut w = pond(&[250]);
    let before = w.state_hash();
    let mut set = |id, v| apply_set_field(&mut w, &schemas(), "koi", id, "koi.colour", "hue", v);
    let fish = crate::id::EntityId::new(FISH, 1);
    for missing in [
        crate::id::EntityId::new(FISH, 9),
        crate::id::EntityId::new(POND, 1),
    ] {
        assert_eq!(set(missing, 1), Err(ExtError::UnknownEntity(missing)));
    }
    assert!(matches!(set(fish, 360), Err(ExtError::OutOfRange { .. })));
    assert_eq!(w.state_hash(), before, "refused writes change nothing");
    apply_set_field(&mut w, &schemas(), "koi", fish, "koi.colour", "hue", 30).unwrap();
    assert!(names(&w).contains(&"ext"));
    assert_eq!(w.row_hashes("ext").unwrap().len(), 1);
}

/// `Ponds` with other table names.
macro_rules! game_with_tables {
    ($game:ident, $state:ident, $domain:literal, [$($name:literal),*]) => {
        #[derive(Copy, Clone, Debug, PartialEq, Eq)]
        struct $game;
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        struct $state(i64);
        impl StateModule for $state {
            fn tables(&self) -> Vec<(&'static str, StateTable<'_>)> {
                vec![$(($name, StateTable::Value(&self.0))),*]
            }
            fn read(_: &Reader<'_>) -> Result<$state, RestoreError> {
                Ok($state(0))
            }
        }
        impl Game for $game {
            type State = $state;
            type Command = NoInput;
            type Setting = NoInput;
            type Content = ();
            type Services = ();
            type Registries = ();
            type Flags = ();
            type Cadence = ();
            const REPLAY_FORMAT: &'static str = "none";
            const REPLAY_VERSION: u32 = 1;
            const PROFILE: &'static str = "none";
            const SCHEMA_VERSION: u32 = 1;
            const HASH_DOMAIN: &'static str = $domain;
            fn kinds() -> &'static KindSet {
                Ponds::kinds()
            }
            fn streams() -> &'static StreamSet {
                Ponds::streams()
            }
            fn slots() -> &'static SlotSet {
                Ponds::slots()
            }
            fn system(slot: Slot, _: &()) -> ((), Box<dyn System<$game>>) {
                ((), Box::new(Idle(slot.name())))
            }
            fn flags(_: &World<$game>) {}
            fn due(_: (), _: &()) -> bool {
                true
            }
            fn day_begun(_: &()) -> Option<u64> {
                None
            }
        }
    };
}

game_with_tables!(Twice, TwiceState, "t", ["a", "b", "a"]);
game_with_tables!(Shadow, ShadowState, "s", ["clock"]);
game_with_tables!(Blank, BlankState, "b", [""]);
game_with_tables!(NoDomain, NoDomainState, "", ["a"]);

#[test]
fn a_declaration_that_would_lose_data_is_refused() {
    assert_eq!(check_declaration::<Ponds>(), Ok(()));
    assert_eq!(
        check_declaration::<Twice>(),
        Err(DeclarationError::DuplicateTable("a"))
    );
    assert_eq!(
        check_declaration::<Shadow>(),
        Err(DeclarationError::ReservedTable("clock"))
    );
    assert_eq!(
        check_declaration::<Blank>(),
        Err(DeclarationError::BlankTable)
    );
    assert_eq!(
        check_declaration::<NoDomain>(),
        Err(DeclarationError::BlankHashDomain)
    );
}

#[test]
fn stream_counters_advance_per_stream() {
    let mut w = pond(&[]);
    assert_eq!(w.next_stream_counter("s1"), Some(0));
    assert_eq!(w.next_stream_counter("s1"), Some(1));
    assert_eq!(w.next_stream_counter("s2"), Some(0));
    w.rng_counters.insert("full".into(), u32::MAX);
    assert_eq!(w.next_stream_counter("full"), None);
}

#[test]
fn kinds_of_another_game_do_not_parse() {
    assert!(crate::id::EntityId::parse(Ponds::kinds(), "pawn_1").is_err());
}
