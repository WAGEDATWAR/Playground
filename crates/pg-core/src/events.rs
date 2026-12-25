//! Playground's events, declared on the engine's catalog (`ob_content::events`; suggestion S-022, Blueprint §6.2).
//!
//! Every kind Playground emits is declared here: its category, its detail fields and whether it shows by default
//! in the event viewer. `pg events list` prints the catalog, and the overlay's event viewer reads the same
//! declarations.

use ob_content::schema::{Field, FieldSchema, ParamSchema};
use ob_host::console::Severity;
use std::sync::OnceLock;

pub use ob_content::events::{Category, EventCatalog, EventDef};

pub const WORLD: Category = Category::new("world");
pub const MOVEMENT: Category = Category::new("movement");
pub const SCHEDULE: Category = Category::new("schedule");
pub const TASK: Category = Category::new("task");
pub const COMMITMENT: Category = Category::new("commitment");
/// Needs, mood and what they do to a pawn.
pub const LIFE: Category = Category::new("life");
/// Conversations, memories and relationships.
pub const SOCIAL: Category = Category::new("social");

/// The console severity of every event kind of Playground's own (the engine's have theirs in the engine). A new kind must be listed here (a test fails until it
/// is), so nothing the simulation reports is missing from the console or shown at an unconsidered level.
pub const SEVERITIES: &[(&str, Severity)] = &[
    ("setting_changed", Severity::Info),
    ("dev.nudged", Severity::Debug),
    ("dev.day_started", Severity::Debug),
    ("map.created", Severity::Info),
    ("town.generated", Severity::Info),
    ("pawn.spawned", Severity::Debug),
    ("object.spawned", Severity::Debug),
    ("object.contained", Severity::Debug),
    ("world_edited", Severity::Info),
    ("move.requested", Severity::Debug),
    ("move.arrived", Severity::Debug),
    ("move.failed", Severity::Warn),
    ("move.sidestep", Severity::Debug),
    ("schedule.planned", Severity::Debug),
    ("schedule.replanned", Severity::Debug),
    ("need.urgent", Severity::Info),
    ("need.critical", Severity::Warn),
    ("pawn.collapsed", Severity::Warn),
    ("pawn.recovered", Severity::Info),
    ("mood.changed", Severity::Debug),
    ("conversation.started", Severity::Debug),
    ("conversation.closed", Severity::Info),
    ("conversation.cancelled", Severity::Debug),
    ("dialogue.recorded", Severity::Debug),
    ("memory.created", Severity::Debug),
    ("memory.expired", Severity::Debug),
    ("relationship.label_changed", Severity::Info),
    ("task.started", Severity::Debug),
    ("task.done", Severity::Debug),
    ("task.failed", Severity::Warn),
    ("commitment.proposed", Severity::Debug),
    ("commitment.accepted", Severity::Debug),
    ("commitment.declined", Severity::Info),
    ("commitment.expired", Severity::Info),
    ("commitment.active", Severity::Debug),
    ("commitment.completed", Severity::Info),
    ("commitment.failed", Severity::Warn),
    ("commitment.cancelled", Severity::Info),
];

fn id(kind: &str) -> Field {
    Field::required(FieldSchema::EntityId {
        kind: kind.to_owned(),
    })
}

fn tile() -> Field {
    Field::required(FieldSchema::Tile)
}

fn int() -> Field {
    Field::required_int(0, i64::MAX)
}

/// A signed whole number (a change that can be negative).
fn signed() -> Field {
    Field::required_int(-1_000_000_000, 1_000_000_000)
}

fn maybe_id(kind: &str) -> Field {
    Field::maybe(FieldSchema::EntityId {
        kind: kind.to_owned(),
    })
}

fn text(max: usize) -> Field {
    Field::required_text(max)
}

fn maybe_text(max: usize) -> Field {
    Field::maybe(FieldSchema::Text { max_len: max })
}

fn schema(fields: &[(&str, Field)]) -> ParamSchema {
    fields
        .iter()
        .fold(ParamSchema::new(), |s, (n, f)| s.field(n, f.clone()))
}

/// The engine's events and Playground's own.
pub fn builtin_catalog() -> EventCatalog {
    let mut c = EventCatalog::engine();
    let mut add = |kind: &str, category, visible: bool, summary: &str, fields: &[(&str, Field)]| {
        c.declare(EventDef {
            kind: kind.to_owned(),
            category,
            fields: schema(fields),
            default_visible: visible,
            summary: summary.to_owned(),
            severity: SEVERITIES
                .iter()
                .find(|(k, _)| *k == kind)
                .map_or(Severity::Debug, |(_, s)| *s),
        });
    };
    add(
        "setting_changed",
        Category::INPUT,
        true,
        "A setting changed.",
        &[("key", text(64)), ("value", int())],
    );
    add(
        "dev.nudged",
        Category::DEV,
        true,
        "Developer command: the probe value changed.",
        &[(
            "amount",
            Field::required_int(i64::from(i32::MIN), i64::from(i32::MAX)),
        )],
    );
    add(
        "dev.day_started",
        Category::DEV,
        true,
        "Developer scaffolding: a day began.",
        &[("day", int())],
    );
    add(
        "map.created",
        WORLD,
        true,
        "A map was created.",
        &[
            ("map", id("map")),
            ("w", int()),
            ("h", int()),
            ("style", Field::required_int(0, 255)),
        ],
    );
    add(
        "pawn.spawned",
        WORLD,
        true,
        "A pawn was created.",
        &[("pawn", id("pawn")), ("tile", tile())],
    );
    add(
        "object.spawned",
        WORLD,
        true,
        "An object was created.",
        &[("object", id("obj")), ("tile", tile())],
    );
    add(
        "object.contained",
        WORLD,
        true,
        "An object was put in a container.",
        &[
            ("object", id("obj")),
            ("owner", id("obj")),
            ("container", text(64)),
        ],
    );
    add(
        "world_edited",
        WORLD,
        true,
        "A map tile was edited.",
        &[
            ("map", id("map")),
            ("tile", tile()),
            ("blocked", Field::required(FieldSchema::Bool)),
        ],
    );
    add(
        "move.requested",
        MOVEMENT,
        true,
        "A pawn was sent somewhere.",
        &[("pawn", id("pawn")), ("to", tile())],
    );
    add(
        "move.arrived",
        MOVEMENT,
        false,
        "A pawn reached its destination.",
        &[("pawn", id("pawn")), ("tile", tile())],
    );
    add(
        "move.failed",
        MOVEMENT,
        true,
        "A pawn's route failed.",
        &[("pawn", id("pawn")), ("reason", text(64))],
    );
    add(
        "move.sidestep",
        MOVEMENT,
        false,
        "A pawn stepped aside to get past another.",
        &[("pawn", id("pawn")), ("tile", tile())],
    );
    add(
        "schedule.planned",
        SCHEDULE,
        true,
        "A pawn's day was planned.",
        &[
            ("pawn", id("pawn")),
            ("day", int()),
            ("reservations", int()),
            ("dropped", int()),
        ],
    );
    add(
        "schedule.replanned",
        SCHEDULE,
        true,
        "The rest of a pawn's day was replanned.",
        &[("pawn", id("pawn")), ("from", int()), ("why", text(400))],
    );
    add(
        "town.generated",
        WORLD,
        true,
        "The town was generated from the world's seed.",
        &[
            ("map", id("map")),
            ("districts", int()),
            ("buildings", int()),
            ("residents", int()),
            ("attempt", int()),
            ("hash", text(64)),
        ],
    );
    add(
        "need.urgent",
        LIFE,
        true,
        "A need fell below its urgent level.",
        &[("pawn", id("pawn")), ("need", text(24)), ("value", int())],
    );
    add(
        "need.critical",
        LIFE,
        true,
        "A need fell below its critical level.",
        &[("pawn", id("pawn")), ("need", text(24)), ("value", int())],
    );
    add(
        "pawn.collapsed",
        LIFE,
        true,
        "A pawn was too exhausted to carry on and collapsed where it stood.",
        &[("pawn", id("pawn"))],
    );
    add(
        "pawn.recovered",
        LIFE,
        true,
        "A collapsed pawn recovered enough to act again.",
        &[("pawn", id("pawn"))],
    );
    add(
        "mood.changed",
        LIFE,
        false,
        "A pawn's mood changed.",
        &[
            ("pawn", id("pawn")),
            ("from", text(24)),
            ("to", text(24)),
            ("rule", text(48)),
        ],
    );
    add(
        "conversation.started",
        SOCIAL,
        false,
        "Two residents began a conversation.",
        &[
            ("a", id("pawn")),
            ("b", id("pawn")),
            ("topic", text(48)),
            ("tone", text(48)),
            ("turns", int()),
        ],
    );
    add(
        "conversation.closed",
        SOCIAL,
        true,
        "A conversation ended and changed how the two feel about each other.",
        &[
            ("a", id("pawn")),
            ("b", id("pawn")),
            ("topic", text(48)),
            ("tone", text(48)),
            ("delta", signed()),
            ("affinity", signed()),
        ],
    );
    add(
        "conversation.cancelled",
        SOCIAL,
        false,
        "A conversation was called off because the two moved apart or one could not carry on.",
        &[("a", id("pawn")), ("b", id("pawn")), ("topic", text(48))],
    );
    add(
        "dialogue.recorded",
        SOCIAL,
        false,
        "The lines a conversation had were recorded into its history.",
        &[
            ("a", id("pawn")),
            ("b", id("pawn")),
            ("started", int()),
            ("when", text(32)),
        ],
    );
    add(
        "memory.created",
        SOCIAL,
        false,
        "A pawn formed a memory.",
        &[
            ("pawn", id("pawn")),
            ("memory", id("mem")),
            ("other", maybe_id("pawn")),
            ("topic", text(48)),
            ("importance", int()),
        ],
    );
    add(
        "memory.expired",
        SOCIAL,
        false,
        "A pawn forgot a memory (it faded, or was crowded out by more important ones).",
        &[
            ("pawn", id("pawn")),
            ("memory", id("mem")),
            ("why", text(24)),
        ],
    );
    add(
        "relationship.label_changed",
        SOCIAL,
        true,
        "Two residents' relationship moved to a different label (friendly, friend, wary, ...).",
        &[
            ("a", id("pawn")),
            ("b", id("pawn")),
            ("from", text(48)),
            ("to", text(48)),
            ("affinity", signed()),
        ],
    );
    add(
        "task.started",
        TASK,
        false,
        "A pawn began a task.",
        &[
            ("pawn", id("pawn")),
            ("reservation", int()),
            ("action", text(64)),
        ],
    );
    add(
        "task.done",
        TASK,
        false,
        "A pawn finished a task.",
        &[
            ("pawn", id("pawn")),
            ("reservation", int()),
            ("action", text(64)),
        ],
    );
    add(
        "task.failed",
        TASK,
        true,
        "A task ended in failure, with the reason.",
        &[
            ("pawn", id("pawn")),
            (
                "reservation",
                Field::maybe(FieldSchema::Int {
                    min: 0,
                    max: i64::MAX,
                }),
            ),
            ("reason", Field::required(FieldSchema::Any)),
            ("explain", text(400)),
        ],
    );
    add(
        "commitment.proposed",
        COMMITMENT,
        true,
        "One pawn asked another to meet.",
        &[
            ("commitment", id("cmt")),
            ("proposer", id("pawn")),
            ("invitee", id("pawn")),
            ("start", int()),
            ("len", int()),
        ],
    );
    for (state, summary) in [
        (
            "accepted",
            "The invitee accepted; both schedules reserved the time.",
        ),
        ("declined", "The invitee declined."),
        ("expired", "The proposal expired unanswered."),
        ("active", "The commitment began."),
        ("completed", "Both pawns kept the commitment."),
        ("failed", "The commitment failed."),
        ("cancelled", "The commitment was cancelled."),
    ] {
        let mut fields = vec![("commitment", id("cmt")), ("explain", maybe_text(400))];
        if state == "completed" || state == "failed" {
            fields.push(("proposer", id("pawn")));
            fields.push(("invitee", id("pawn")));
        }
        add(
            &format!("commitment.{state}"),
            COMMITMENT,
            true,
            summary,
            &fields,
        );
    }
    c
}

/// The shared catalog.
pub fn catalog() -> &'static EventCatalog {
    static CATALOG: OnceLock<EventCatalog> = OnceLock::new();
    CATALOG.get_or_init(builtin_catalog)
}

#[cfg(test)]
mod tests;
