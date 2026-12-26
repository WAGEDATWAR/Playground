//! The components Playground adds to the engine's: what residents can do at an object, and what using it does to
//! their needs.

use ob_content::schema::{Field, FieldSchema, ParamSchema};
use ob_content::{ComponentDef, ComponentName, ComponentRegistry, Origin};

/// The engine's components and Playground's. Every content set of the game is built with these.
pub fn registry() -> ComponentRegistry {
    let mut r = ComponentRegistry::builtin();
    for (name, doc, schema) in defs() {
        // The names are literals; the test below fails if one is invalid or already taken.
        if let Ok(name) = ComponentName::new(name) {
            let _ = r.register(ComponentDef {
                name,
                schema,
                origin: Origin::Builtin,
                doc: doc.to_owned(),
            });
        }
    }
    r
}

fn defs() -> [(&'static str, &'static str, ParamSchema); 2] {
    [
        (
            "interaction",
            "Named interaction points a pawn can use (sit, sleep, eat, ...).",
            ParamSchema::new().field(
                "points",
                Field::list(
                    FieldSchema::Object(
                        ParamSchema::new()
                            .field("name", Field::required_text(32))
                            .field("dx", Field::int(-8, 8, 0))
                            .field("dy", Field::int(-8, 8, 0))
                            .field("slots", Field::int(1, 8, 1)),
                    ),
                    16,
                ),
            ),
        ),
        (
            "needs_restore",
            "Per-minute need changes while used.",
            ParamSchema::new().field(
                "effects",
                Field::list(
                    FieldSchema::Object(
                        ParamSchema::new()
                            .field(
                                "need",
                                Field::required_enum(&["hunger", "energy", "social"]),
                            )
                            .field("per_minute", Field::required_int(-1000, 1000)),
                    ),
                    8,
                ),
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playground_has_its_eight_components() {
        let names: Vec<_> = registry().iter().map(|d| d.name.to_string()).collect();
        assert_eq!(
            names,
            [
                "appearance",
                "container",
                "damage",
                "durability",
                "interaction",
                "needs_restore",
                "physical",
                "value"
            ]
        );
    }
}
