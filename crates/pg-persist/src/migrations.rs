//! The save migrations Playground ships (Blueprint §13.5).
//!
//! The world schema is 4. Schema 3 (Stage 0) is the oldest that ever shipped; the chain brings it to 4 by adding
//! the social tables and the resident fields of Stage 1. The pinned v3 and v4 fixtures exercise it.

use ob_persist::migrate::Migration;
use pg_core::canon::Canon;

/// The chain this build ships: 3 to 4.
pub(crate) fn steps() -> Vec<Migration> {
    vec![Migration {
        from: 3,
        describe: "residents: needs, mood, occupation, household and memories on pawns; households and relationships tables",
        apply: v3_to_v4,
    }]
}

/// Schema 3 to 4 (Stage 1, milestone 1.0). Additive only: every existing pawn gets the new fields at
/// their "nothing yet" values (no occupation, no needs, neutral mood, no household, no memories) and the new
/// tables start empty. Ids and everything else are untouched.
fn v3_to_v4(mut c: Canon) -> Result<Canon, String> {
    let Canon::Map(world) = &mut c else {
        return Err("the world is not an object".into());
    };
    if world.contains_key("households") || world.contains_key("relationships") {
        return Err("a schema 3 save already has social tables".into());
    }
    world.insert("households".to_owned(), Canon::Map(Default::default()));
    world.insert("relationships".to_owned(), Canon::Map(Default::default()));
    world.insert("journal".to_owned(), Canon::List(Vec::new()));
    world.insert(
        "town".to_owned(),
        Canon::map([
            ("districts", Canon::List(Vec::new())),
            ("buildings", Canon::List(Vec::new())),
            ("gathering", Canon::List(Vec::new())),
            ("starting_hash", Canon::Null),
        ]),
    );
    match world.get_mut("settings") {
        Some(Canon::Map(s)) => {
            s.insert("tone".to_owned(), Canon::str("standard"));
        }
        _ => return Err("the world has no settings".into()),
    }
    match world.get_mut("pawns") {
        Some(Canon::Map(pawns)) => {
            for (id, pawn) in pawns.iter_mut() {
                let Canon::Map(p) = pawn else {
                    return Err(format!("pawn {id} is not an object"));
                };
                p.insert("occupation".to_owned(), Canon::Null);
                p.insert("needs".to_owned(), Canon::Map(Default::default()));
                p.insert("mood".to_owned(), Canon::str("neutral"));
                p.insert("household".to_owned(), Canon::Null);
                p.insert("memories".to_owned(), Canon::List(Vec::new()));
                p.insert(
                    "capacities".to_owned(),
                    Canon::map(
                        [
                            "consciousness",
                            "moving",
                            "manipulation",
                            "talking",
                            "eating",
                            "breathing",
                        ]
                        .map(|k| (k, Canon::Int(1000))),
                    ),
                );
                p.insert("home_tile".to_owned(), Canon::Null);
                p.insert("workplace".to_owned(), Canon::Null);
                p.insert("idle_since".to_owned(), Canon::Null);
                p.insert("talk".to_owned(), Canon::Null);
                p.insert("outgoing".to_owned(), Canon::Int(0));
            }
        }
        _ => return Err("the world has no pawns table".into()),
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlaygroundSaves, Saves};

    fn doc(schema: i128) -> Canon {
        Canon::map([("schema", Canon::Int(schema)), ("name", Canon::str("x"))])
    }

    #[test]
    fn the_shipped_chain_reads_schema_3_and_the_current_schema_and_nothing_older() {
        let b = PlaygroundSaves::migrations();
        assert_eq!((b.oldest(), b.current()), (3, 4));
        assert!(b.migrate(doc(2), 2).is_err());
        assert!(b.migrate(doc(i128::from(b.current())), b.current()).is_ok());
        assert!(b.migrate(doc(5), 5).is_err());
    }

    #[test]
    fn the_3_to_4_step_is_additive_and_refuses_what_is_not_a_schema_3_world() {
        let v3 = Canon::map([
            ("schema", Canon::Int(3)),
            ("settings", Canon::map([("slot_minutes", Canon::Int(30))])),
            (
                "pawns",
                Canon::map([("pawn_1", Canon::map([("name", Canon::str("Ann"))]))]),
            ),
        ]);
        let v4 = PlaygroundSaves::migrations().migrate(v3, 3).unwrap();
        assert_eq!(v4.get("schema"), Some(&Canon::Int(4)));
        let pawn = v4.get("pawns").and_then(|p| p.get("pawn_1")).unwrap();
        assert_eq!(
            pawn.get("name"),
            Some(&Canon::str("Ann")),
            "existing fields stay"
        );
        assert_eq!(pawn.get("mood"), Some(&Canon::str("neutral")));
        assert_eq!(pawn.get("occupation"), Some(&Canon::Null));
        assert!(v4.get("households").is_some() && v4.get("relationships").is_some());
        for bad in [
            Canon::map([("schema", Canon::Int(3))]),
            Canon::map([
                ("schema", Canon::Int(3)),
                ("settings", Canon::map::<String>([])),
                ("pawns", Canon::List(vec![])),
            ]),
            Canon::map([
                ("schema", Canon::Int(3)),
                ("settings", Canon::map::<String>([])),
                ("pawns", Canon::map([("pawn_1", Canon::Int(1))])),
            ]),
        ] {
            assert!(matches!(
                PlaygroundSaves::migrations().migrate(bad, 3),
                Err(ob_persist::migrate::MigrateError::Failed { from: 3, .. })
            ),);
        }
    }
}
