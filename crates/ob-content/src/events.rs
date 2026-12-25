//! The typed event catalog (suggestion S-022, Blueprint §6.2).
//!
//! Events are `(kind, detail)` values ([`ob_kernel::event::Event`]) and are not part of hashed state, but every
//! kind is declared once in a catalog: its category, its detail fields (the same schema machinery as
//! components), whether it shows by default in the event viewer and how serious the console finds it. Debug
//! builds validate every event a step emits, so a mistyped kind or a forgotten field fails a test immediately.
//!
//! [`EventCatalog::engine`] holds the kinds the engine itself emits. A game declares its own on top of them, and
//! packs add events as `<pack>.<kind>` through [`EventCatalog::register`].

use crate::report::ValidationReport;
use crate::schema::{Field, ParamSchema};
use ob_canon::Canon;
use ob_host::console::Severity;
use ob_kernel::event::Event;
use std::collections::BTreeMap;

/// What an event is about, for filtering. A game names its own.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Category(&'static str);

impl Category {
    /// Settings and commands entering the simulation.
    pub const INPUT: Category = Category::new("input");
    /// Developer tools and scaffolding.
    pub const DEV: Category = Category::new("dev");
    /// Declared by a content pack, or about one.
    pub const PACK: Category = Category::new("pack");

    pub const fn new(name: &'static str) -> Category {
        Category(name)
    }

    pub const fn name(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct EventDef {
    pub kind: String,
    pub category: Category,
    pub fields: ParamSchema,
    /// Shown in the event viewer unless the player filters it out (noisy kinds default to hidden).
    pub default_visible: bool,
    pub summary: String,
    /// How the developer console shows it (milestone 1.3a). Routine detail is Debug; what a developer should
    /// notice is Info, Warn or Error.
    pub severity: Severity,
}

#[derive(Clone, Debug, Default)]
pub struct EventCatalog {
    defs: BTreeMap<String, EventDef>,
}

impl EventCatalog {
    pub fn new() -> EventCatalog {
        EventCatalog::default()
    }

    /// The events the engine itself emits: refused inputs, and what happens to packs' scripts.
    pub fn engine() -> EventCatalog {
        let text = Field::required_text;
        let mut c = EventCatalog::new();
        let mut add = |kind: &str, category, severity, summary: &str, fields: ParamSchema| {
            c.declare(EventDef {
                kind: kind.to_owned(),
                category,
                fields,
                default_visible: true,
                summary: summary.to_owned(),
                severity,
            });
        };
        add(
            "input_rejected",
            Category::INPUT,
            Severity::Warn,
            "A command or setting change was refused.",
            ParamSchema::new()
                .field(
                    "command",
                    Field::maybe(crate::schema::FieldSchema::Text { max_len: 64 }),
                )
                .field("reason", text(400)),
        );
        add(
            "script.error",
            Category::PACK,
            Severity::Error,
            "A pack's script failed; the call was discarded.",
            ParamSchema::new()
                .field("pack", text(64))
                .field("point", text(96))
                .field("message", text(400)),
        );
        add(
            "script.quarantined",
            Category::PACK,
            Severity::Error,
            "A pack was switched off for the session after repeated script errors.",
            ParamSchema::new()
                .field("pack", text(64))
                .field("reason", text(200)),
        );
        add(
            "script.log",
            Category::PACK,
            Severity::Info,
            "A script pack printed a line with pg.log.info or pg.log.warn.",
            ParamSchema::new()
                .field("pack", text(64))
                .field("level", text(8))
                .field("text", text(400)),
        );
        c
    }

    /// Declares one of the game's own events, replacing an earlier declaration of the same kind.
    pub fn declare(&mut self, def: EventDef) {
        self.defs.insert(def.kind.clone(), def);
    }

    /// Declares a pack event. The kind must be `<pack>.<name>`.
    pub fn register(
        &mut self,
        pack: &str,
        name: &str,
        fields: ParamSchema,
        default_visible: bool,
        summary: &str,
    ) -> Result<(), String> {
        let ok_part = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        };
        if !ok_part(pack) || !ok_part(name) {
            return Err(format!("'{pack}.{name}' is not a valid event kind"));
        }
        let kind = format!("{pack}.{name}");
        if self.defs.contains_key(&kind) {
            return Err(format!("event '{kind}' is already declared"));
        }
        self.defs.insert(
            kind.clone(),
            EventDef {
                kind,
                category: Category::PACK,
                fields,
                default_visible,
                summary: summary.to_owned(),
                severity: Severity::Info,
            },
        );
        Ok(())
    }

    /// What the developer console shows for an event: its severity and one line of text, `kind key=value ...`
    /// with the fields in name order. A `script.log` line shows the pack's own text at the level it chose;
    /// an unknown kind shows as Warn so it is noticed rather than lost.
    pub fn console_line(&self, e: &Event) -> (Severity, String) {
        let Some(def) = self.get(&e.kind) else {
            // Packs declare their own events; the game's are all in the catalog (and checked in debug builds).
            return (
                Severity::Info,
                format!("{} {}", e.kind, e.detail.to_canonical_string()),
            );
        };
        let text = |k: &str| e.detail.get(k).and_then(Canon::as_str).map(str::to_owned);
        if e.kind == "script.log" {
            let sev = if text("level").as_deref() == Some("warn") {
                Severity::Warn
            } else {
                Severity::Info
            };
            return (
                sev,
                format!(
                    "[{}] {}",
                    text("pack").unwrap_or_default(),
                    text("text").unwrap_or_default()
                ),
            );
        }
        let mut line = e.kind.clone();
        let explain = text("explain");
        if let Canon::Map(m) = &e.detail {
            for (k, v) in m {
                // An explanation replaces the machine-readable reason it comes with.
                if explain.is_some() && (k == "explain" || k == "reason") {
                    continue;
                }
                let shown = match v {
                    Canon::Str(s) => s.clone(),
                    other => other.to_canonical_string(),
                };
                line.push_str(&format!(" {k}={shown}"));
            }
        }
        if let Some(why) = explain {
            line.push_str(&format!(": {why}"));
        }
        (def.severity, line)
    }

    /// The console severity of `kind` without formatting anything; kinds this catalog does not know (a
    /// pack's) are Info.
    pub fn severity_of(&self, kind: &str) -> Severity {
        self.get(kind).map_or(Severity::Info, |d| d.severity)
    }

    pub fn get(&self, kind: &str) -> Option<&EventDef> {
        self.defs.get(kind)
    }

    /// Declarations in kind order.
    pub fn iter(&self) -> impl Iterator<Item = &EventDef> {
        self.defs.values()
    }

    /// Checks an event against its declaration.
    pub fn validate(&self, e: &Event) -> Result<(), String> {
        let def = self.defs.get(&e.kind).ok_or_else(|| {
            format!(
                "event kind '{}' is not in the catalog{}",
                e.kind,
                crate::hints::hint(&e.kind, self.defs.keys().map(String::as_str))
            )
        })?;
        let mut report = ValidationReport::new();
        def.fields.check(&e.detail, &e.kind, &mut report);
        let first = report.errors().next().map(|i| {
            format!(
                "event '{}' has a bad detail: {}: {}",
                e.kind, i.path, i.message
            )
        });
        first.map_or(Ok(()), Err)
    }

    /// Validates a batch, returning every problem.
    pub fn validate_all<'a>(&self, events: impl IntoIterator<Item = &'a Event>) -> Vec<String> {
        events
            .into_iter()
            .filter_map(|e| self.validate(e).err())
            .collect()
    }
}
