//! The scripting API as data: the single source of truth for what a pack can call (Blueprint §23.1, §23.7,
//! §23.11, §23.12).
//!
//! The engine's areas ([`ENGINE_FUNCTIONS`]) are under `eng.*` and are the same in every game on Oberon. A game
//! adds its own functions under a name of its own, the types its views have, and the points where it asks packs
//! for a value (D-097, ED-008). The two together are its [`Api`].
//!
//! Pure data, no VM. Everything that must agree about the API reads it from an [`Api`]: the script host
//! installs only what a pack's capabilities allow, the game takes hook clamps and combiners from it, pack lint
//! checks API use and gives "did you mean" hints, and the generators here write the Luau definitions and the
//! reference documentation. There is no second, hand-maintained surface.
#![forbid(unsafe_code)]

mod hints;

pub use hints::{closest, edit_distance, hint};
pub use ob_kernel::hooks::{Combiner, HookPoint};

use std::collections::BTreeSet;

/// The API version this build offers. `0.x` is unstable through Stage 10 (Blueprint §23.11). A pack manifest
/// asks for one version, so a game's own functions are dated with it too.
pub const API_VERSION: (u32, u32) = (0, 2);

/// A capability a pack declares and the player approves (Blueprint §23.2).
pub const CAPABILITIES: [&str; 7] = [
    "read",
    "data",
    "systems",
    "world-write",
    "worldgen",
    "ai",
    "dev",
];

/// When a function may be called.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Only while the entry script runs (registration); afterwards the registries are closed.
    Load,
    /// Any time.
    Any,
}

/// The top-level table of the engine's functions, the same in every game.
pub const ENGINE: &str = "eng";

/// One function of the API.
#[derive(Copy, Clone, Debug)]
pub struct ApiFn {
    /// The top-level table the function lives in: [`ENGINE`], or the game's own ([`Api::root`]).
    pub root: &'static str,
    /// The module below the root, empty for `<root>.<name>` itself (for example `components`).
    pub module: &'static str,
    pub name: &'static str,
    /// The capability needed, or `None` when any pack may call it.
    pub capability: Option<&'static str>,
    pub phase: Phase,
    pub since: &'static str,
    pub deprecated_in: Option<&'static str>,
    /// The Luau function type, as written in the generated definitions.
    pub signature: &'static str,
    pub summary: &'static str,
}

fn join(root: &str, module: &str, name: &str) -> String {
    if module.is_empty() {
        format!("{root}.{name}")
    } else {
        format!("{root}.{module}.{name}")
    }
}

impl ApiFn {
    /// The canonical path: `eng.components.register`.
    pub fn path(&self) -> String {
        join(self.root, self.module, self.name)
    }
}

/// A named Luau type used by signatures.
#[derive(Copy, Clone, Debug)]
pub struct ApiType {
    pub name: &'static str,
    pub definition: &'static str,
}

/// The types the engine's own functions use.
pub const ENGINE_TYPES: &[ApiType] = &[
    ApiType {
        name: "FieldSpec",
        definition: "{ kind: \"int\", min: number, max: number, default: number }",
    },
    ApiType {
        name: "ComponentSpec",
        definition: "{ name: string, applies_to: { string }, fields: { [string]: FieldSpec }, version: number? }",
    },
    ApiType {
        name: "Query",
        definition: "{ kind: string, with: { string }? }",
    },
    ApiType {
        name: "Command",
        definition: "{ op: string, entity: string, component: string, field: string, value: number }",
    },
    ApiType {
        name: "CommandBuffer",
        definition: "{ set_field: (self: CommandBuffer, entity: string, component: string, field: string, value: number) -> () }",
    },
    ApiType {
        name: "Event",
        definition: "{ kind: string, tick: number, detail: { [string]: any } }",
    },
    ApiType {
        name: "SystemSpec",
        definition: "{ id: string, cadence: string, after: string?, query: Query, writes: { string }?, run: (ctx: Context, entity: Entity) -> () }",
    },
];

/// The types the engine's functions use but only the game can define, because they describe its world: what a
/// script sees of an entity, and what a handler is told about the tick.
pub const GAME_TYPES: [&str; 3] = ["Entity", "Context", "EventContext"];

/// The engine's functions, in API 0.2.
pub const ENGINE_FUNCTIONS: &[ApiFn] = &[
    ApiFn {
        root: ENGINE,
        module: "pack",
        name: "id",
        capability: Some("read"),
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "() -> string",
        summary: "The id of the running pack.",
    },
    ApiFn {
        root: ENGINE,
        module: "components",
        name: "register",
        capability: Some("data"),
        phase: Phase::Load,
        since: "0.1",
        deprecated_in: None,
        signature: "(spec: ComponentSpec) -> ()",
        summary: "Declares a component stored as `<pack>.<name>`; its fields are saved, hashed and validated by the core.",
    },
    ApiFn {
        root: ENGINE,
        module: "systems",
        name: "register",
        capability: Some("systems"),
        phase: Phase::Load,
        since: "0.1",
        deprecated_in: None,
        signature: "(spec: SystemSpec) -> ()",
        summary: "Registers a system the pipeline runs on the given cadence for every entity matching the query.",
    },
    ApiFn {
        root: ENGINE,
        module: "hooks",
        name: "on",
        capability: Some("data"),
        phase: Phase::Load,
        since: "0.1",
        deprecated_in: None,
        signature: "(point: string, fn: (ctx: { [string]: any }) -> number) -> ()",
        summary: "Adds a bounded value hook; the engine combines the packs' answers and clamps the result.",
    },
    ApiFn {
        root: ENGINE,
        module: "events",
        name: "on",
        capability: Some("data"),
        phase: Phase::Load,
        since: "0.2",
        deprecated_in: None,
        signature: "(kind: string, fn: (ctx: EventContext, event: Event) -> ()) -> ()",
        summary: "Reads the event stream: the game calls `fn` once for every event of `kind` (a kind of its event catalog) emitted earlier in the same tick, in emission order. When the event names a live entity as its subject, `ctx` has a read-only view of it. The handler may buffer writes to the pack's own components through `ctx.cmd`; it cannot change or emit events.",
    },
    ApiFn {
        root: ENGINE,
        module: "field",
        name: "int",
        capability: Some("data"),
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(min: number, max: number, default: number) -> FieldSpec",
        summary: "An integer field with a range and a default.",
    },
    ApiFn {
        root: ENGINE,
        module: "",
        name: "rand",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(stream: string, ...: number | string) -> number",
        summary: "A deterministic 32-bit draw on the pack's stream, a pure function of the world seed, the stream and the keys.",
    },
    ApiFn {
        root: ENGINE,
        module: "math",
        name: "idiv",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(a: number, b: number) -> number",
        summary: "Integer division rounding toward negative infinity; errors on a zero divisor.",
    },
    ApiFn {
        root: ENGINE,
        module: "math",
        name: "muldiv",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(a: number, b: number, c: number) -> number",
        summary: "`a * b / c` in exact integer arithmetic, rounding half up.",
    },
    ApiFn {
        root: ENGINE,
        module: "math",
        name: "isqrt",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(n: number) -> number",
        summary: "The integer square root, rounded down.",
    },
    ApiFn {
        root: ENGINE,
        module: "math",
        name: "lerp_permille",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(a: number, b: number, t: number) -> number",
        summary: "Interpolates from `a` to `b` by `t` thousandths.",
    },
    ApiFn {
        root: ENGINE,
        module: "log",
        name: "info",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(message: string) -> ()",
        summary: "Writes to the pack's log (rate-limited).",
    },
    ApiFn {
        root: ENGINE,
        module: "log",
        name: "warn",
        capability: None,
        phase: Phase::Any,
        since: "0.1",
        deprecated_in: None,
        signature: "(message: string) -> ()",
        summary: "Writes a warning to the pack's log (rate-limited).",
    },
];

/// The API of one game: the engine's functions plus the game's own.
#[derive(Debug)]
pub struct Api {
    /// The game's name, for the documentation.
    pub game: &'static str,
    /// The top-level table of the game's own functions. It exists even when the game has none.
    pub root: &'static str,
    /// The API version whose engine functions this game published under its own root, before they had one of
    /// their own. They keep working there under their old names. `None` for a game that never did.
    pub aliases_from: Option<&'static str>,
    /// The game's own functions. Each registers one table of plain data while a pack loads.
    pub functions: &'static [ApiFn],
    /// The types the game defines, [`GAME_TYPES`] among them.
    pub types: &'static [ApiType],
    /// Where the game asks packs for a value.
    pub hook_points: &'static [HookPoint],
    /// Where this is declared and which command prints it, for the header of the generated files.
    pub source: &'static str,
    pub command: &'static str,
}

impl Api {
    /// Every function: the engine's, then the game's.
    pub fn functions(&self) -> impl Iterator<Item = &'static ApiFn> {
        ENGINE_FUNCTIONS.iter().chain(self.functions)
    }

    /// Every named type: the engine's, then the game's.
    pub fn types(&self) -> impl Iterator<Item = &'static ApiType> {
        ENGINE_TYPES.iter().chain(self.types)
    }

    /// The top-level tables a script sees.
    pub fn roots(&self) -> [&'static str; 2] {
        [ENGINE, self.root]
    }

    pub fn hook_point(&self, id: &str) -> Option<&'static HookPoint> {
        self.hook_points.iter().find(|h| h.id == id)
    }

    /// The old name of an engine function under the game's root ([`Api::aliases_from`]).
    pub fn alias(&self, f: &ApiFn) -> Option<String> {
        (f.root == ENGINE && self.aliases_from == Some(f.since))
            .then(|| join(self.root, f.module, f.name))
    }

    /// Every path a script may call `f` by: the canonical one, then the alias.
    pub fn paths(&self, f: &ApiFn) -> Vec<String> {
        std::iter::once(f.path()).chain(self.alias(f)).collect()
    }

    /// All function paths a script may use, for lint and hints.
    pub fn function_paths(&self) -> Vec<String> {
        self.functions().flat_map(|f| self.paths(f)).collect()
    }

    /// The function a full path names, by its canonical name or its alias.
    pub fn find_path(&self, path: &str) -> Option<&'static ApiFn> {
        self.functions()
            .find(|f| self.paths(f).iter().any(|p| p == path))
    }

    /// The hint for an unknown path, such as `eng.hook.on`.
    pub fn unknown_path_hint(&self, path: &str) -> String {
        let all = self.function_paths();
        hint(path, all.iter().map(String::as_str))
    }

    /// The functions a pack with `capabilities` may use.
    pub fn allowed_functions(&self, capabilities: &[&str]) -> Vec<&'static ApiFn> {
        self.functions()
            .filter(|f| f.capability.is_none_or(|c| capabilities.contains(&c)))
            .collect()
    }

    /// What is wrong with the declaration. Every game calls this from a test and expects nothing.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.root.is_empty() || self.root == ENGINE {
            out.push(format!("'{}' cannot be the game's own root", self.root));
        }
        for f in self.functions {
            let path = f.path();
            if f.root != self.root {
                out.push(format!("{path} is not under '{}'", self.root));
            }
            if f.module.is_empty() || f.phase != Phase::Load {
                out.push(format!(
                    "{path}: a game's function is in a module and registers something while a pack loads"
                ));
            }
        }
        for f in self.functions() {
            let path = f.path();
            if f.summary.is_empty() || !f.signature.starts_with('(') {
                out.push(format!("{path} has no summary or no signature"));
            }
            if f.capability.is_some_and(|c| !CAPABILITIES.contains(&c)) {
                out.push(format!("{path} needs a capability that does not exist"));
            }
        }
        let mut seen = BTreeSet::new();
        for p in self.function_paths() {
            if !seen.insert(p.clone()) {
                out.push(format!("{p} names two functions"));
            }
        }
        let mut types = BTreeSet::new();
        for t in self.types() {
            if !types.insert(t.name) {
                out.push(format!("type {} is defined twice", t.name));
            }
        }
        for t in GAME_TYPES {
            if !types.contains(t) {
                out.push(format!("the game must define the type {t}"));
            }
        }
        let mut points = BTreeSet::new();
        for h in self.hook_points {
            if !points.insert(h.id) {
                out.push(format!("hook point {} is declared twice", h.id));
            }
            if h.default < h.min || h.default > h.max {
                out.push(format!("hook point {}: the default is out of range", h.id));
            }
        }
        out
    }

    /// Luau type definitions for editors (Blueprint §23.12).
    pub fn render_luau_defs(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "--!strict\n-- Generated from {} (API {}.{}). Do not edit; regenerate with `{} --luau`.\n\n",
            self.source, API_VERSION.0, API_VERSION.1, self.command
        ));
        for t in self.types() {
            out.push_str(&format!("export type {} = {}\n", t.name, t.definition));
        }
        for root in self.roots() {
            // What this table holds: its own functions, and for the game's the aliases of engine functions.
            let members: Vec<(&ApiFn, bool)> = self
                .functions()
                .filter_map(|f| {
                    if f.root == root {
                        Some((f, false))
                    } else if root == self.root && self.alias(f).is_some() {
                        Some((f, true))
                    } else {
                        None
                    }
                })
                .collect();
            out.push_str(&format!("\ndeclare {root}: {{\n"));
            let mut modules: Vec<&str> = members.iter().map(|(f, _)| f.module).collect();
            modules.sort_unstable();
            modules.dedup();
            let line = |f: &ApiFn, alias: bool, indent: &str| {
                let note = if alias {
                    format!(
                        "{indent}-- Old name of `{}`, kept through API 0.x.\n",
                        f.path()
                    )
                } else {
                    format!("{indent}-- {}\n", f.summary)
                };
                format!("{note}{indent}{}: {},\n", f.name, f.signature)
            };
            for m in &modules {
                if m.is_empty() {
                    continue;
                }
                out.push_str(&format!("    {m}: {{\n"));
                for (f, alias) in members.iter().filter(|(f, _)| f.module == *m) {
                    out.push_str(&line(f, *alias, "        "));
                }
                out.push_str("    },\n");
            }
            for (f, alias) in members.iter().filter(|(f, _)| f.module.is_empty()) {
                out.push_str(&line(f, *alias, "    "));
            }
            out.push_str("}\n");
        }
        out
    }

    /// Reference documentation in Markdown.
    pub fn render_docs(&self) -> String {
        let mut out = format!(
            "# The scripting API {}.{}\n\nGenerated from `{}`. The API is unstable (`0.x`) until Stage 11.\n\nEngine areas are under `{ENGINE}.*` (shared by every game on Oberon); {}'s own areas are under `{}.*`.",
            API_VERSION.0, API_VERSION.1, self.source, self.game, self.root
        );
        if let Some(v) = self.aliases_from {
            out.push_str(&format!(
                " The engine functions API {v} published under `{}.*` keep working under their old names through API 0.x.",
                self.root
            ));
        }
        out.push_str("\n\n## Functions\n\n| Function | Also as | Capability | When | Since | Description |\n| --- | --- | --- | --- | --- | --- |\n");
        for f in self.functions() {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} |\n",
                f.path(),
                self.alias(f)
                    .map_or_else(|| "-".to_owned(), |a| format!("`{a}`")),
                f.capability.unwrap_or("none"),
                if f.phase == Phase::Load {
                    "load only"
                } else {
                    "any time"
                },
                f.since,
                f.summary
            ));
        }
        out.push_str("\n## Hook points\n\n| Point | Combiner | Range | Default | Description |\n| --- | --- | --- | --- | --- |\n");
        for h in self.hook_points {
            out.push_str(&format!(
                "| `{}` | {} | {}..{} | {} | {} Context: `{}`. |\n",
                h.id,
                h.combiner.name(),
                h.min,
                h.max,
                h.default,
                h.summary,
                h.context
            ));
        }
        out.push_str("\n## Capabilities\n\n");
        for c in CAPABILITIES {
            out.push_str(&format!("- `{c}`\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: ApiFn = ApiFn {
        root: "farm",
        module: "crops",
        name: "register",
        capability: Some("data"),
        phase: Phase::Load,
        since: "0.2",
        deprecated_in: None,
        signature: "(spec: Crop) -> ()",
        summary: "Adds a crop.",
    };
    const fn ty(name: &'static str) -> ApiType {
        ApiType {
            name,
            definition: "{}",
        }
    }
    const FARM: Api = Api {
        game: "Farm",
        root: "farm",
        aliases_from: None,
        functions: &[SET],
        types: &[ty("Entity"), ty("Context"), ty("EventContext"), ty("Crop")],
        hook_points: &[],
        source: "farm-api",
        command: "farm docs",
    };

    #[test]
    fn a_game_has_the_engine_functions_and_its_own() {
        assert_eq!(FARM.problems(), Vec::<String>::new());
        assert_eq!(FARM.functions().count(), ENGINE_FUNCTIONS.len() + 1);
        assert!(FARM.find_path("farm.crops.register").is_some());
        assert!(FARM.find_path("eng.rand").is_some());
        assert!(
            FARM.find_path("farm.rand").is_none(),
            "no aliases unless the game asks for them"
        );
        assert_eq!(
            FARM.unknown_path_hint("farm.crop.register"),
            " (did you mean 'farm.crops.register'?)"
        );
        let old = Api {
            aliases_from: Some("0.1"),
            ..FARM
        };
        assert_eq!(old.find_path("farm.rand").unwrap().path(), "eng.rand");
        assert!(old.find_path("farm.events.on").is_none(), "new in 0.2");
        assert_eq!(old.problems(), Vec::<String>::new());
    }

    #[test]
    fn capabilities_decide_what_is_allowed() {
        let paths = |caps: &[&str]| -> Vec<String> {
            let fns = FARM.allowed_functions(caps);
            fns.iter().map(|f| f.path()).collect()
        };
        assert!(paths(&[]).contains(&"eng.rand".to_owned()));
        assert!(!paths(&[]).contains(&"farm.crops.register".to_owned()));
        assert!(paths(&["data"]).contains(&"farm.crops.register".to_owned()));
        assert!(!paths(&["data"]).contains(&"eng.systems.register".to_owned()));
    }

    #[test]
    fn a_wrong_declaration_is_reported() {
        let found = |api: Api, needle: &str| {
            let all = api.problems();
            assert!(all.iter().any(|p| p.contains(needle)), "{needle}: {all:?}");
        };
        found(
            Api {
                root: ENGINE,
                ..FARM
            },
            "own root",
        );
        found(
            Api {
                root: "ranch",
                ..FARM
            },
            "not under 'ranch'",
        );
        found(Api { types: &[], ..FARM }, "must define the type Entity");
        found(
            Api {
                functions: &[SET, SET],
                ..FARM
            },
            "two functions",
        );
        const LATE: ApiFn = ApiFn {
            phase: Phase::Any,
            ..SET
        };
        found(
            Api {
                functions: &[LATE],
                ..FARM
            },
            "while a pack loads",
        );
        const ODD: ApiFn = ApiFn {
            capability: Some("fly"),
            ..SET
        };
        found(
            Api {
                functions: &[ODD],
                ..FARM
            },
            "does not exist",
        );
    }

    #[test]
    fn the_generated_files_mention_everything() {
        let (defs, docs) = (FARM.render_luau_defs(), FARM.render_docs());
        for f in FARM.functions() {
            assert!(defs.contains(&format!("{}: {}", f.name, f.signature)));
            assert!(docs.contains(&f.path()));
        }
        for t in FARM.types() {
            assert!(defs.contains(&format!("export type {} =", t.name)));
        }
        assert!(defs.contains("declare eng: {") && defs.contains("declare farm: {"));
        assert!(docs.contains("Farm's own areas are under `farm.*`"));
        assert!(!docs.contains("old names"), "this game has no aliases");
    }
}
