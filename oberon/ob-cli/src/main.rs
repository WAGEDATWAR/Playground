//! `ob`: the engine's commands for the sample game, Orchard. Playground's tool, `pg`, has the same ones and more.

use ob_api::Api;
use ob_cli::args::{parse, Spec};
use ob_cli::{api, content, events, kernel, replay, Command, Tool};
use ob_content::events::{Category, EventCatalog, EventDef};
use ob_content::schema::{Field, FieldSchema, ParamSchema};
use ob_content::ComponentRegistry;
use ob_host::Severity;
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::replay::ReplayLog;
use ob_kernel::sim::Sim;
use ob_persist::codec::FileKind;
use ob_persist::migrate::Migrations;
use ob_persist::{Names, Saves};
use ob_sample::{Orchard, OrchardWorld, HOOK_POINTS, TICKS_PER_DAY};
use std::process::ExitCode;
use std::sync::OnceLock;

struct OrchardTool;

/// Orchard packs hold templates only; there are none until a folder is named.
impl content::ContentTool for OrchardTool {
    type Tables = ();
    const GAME: &'static str = "Orchard";
    const DEFAULT_PACKS: &'static [&'static str] = &[];

    fn components() -> ComponentRegistry {
        ComponentRegistry::builtin()
    }
}

impl replay::ReplayTool for OrchardTool {
    type Saves = OrchardSaves;

    fn load_content(dirs: &[String]) -> Result<replay::Content<OrchardTool>, String> {
        if dirs.is_empty() {
            Ok(().into())
        } else {
            Err("the simulation of Orchard uses no content".into())
        }
    }

    fn describe_tick(tick: u64) -> String {
        format!("day {}", tick / TICKS_PER_DAY)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct OrchardSaves;

const fn file(magic: [u8; 8], extension: &'static str) -> FileKind {
    FileKind {
        product: "Orchard",
        magic,
        extension,
    }
}

impl Saves for OrchardSaves {
    type Game = Orchard;
    const NAMES: Names = Names {
        product: "Orchard",
        save: file(*b"ORSAVE\0\x01", "orsave"),
        log: file(*b"ORRLOG\0\x01", "orlog"),
        bundle: file(*b"ORBNDL\0\x01", "orbundle"),
        manifest_format: "orchard-world",
        export_format: "orchard-export",
        bundle_format: "orchard-bugbundle",
    };
    const COUNTS: &'static [&'static str] = &["trees"];

    fn counts(world: &OrchardWorld) -> Vec<u32> {
        vec![u32::try_from(world.game.trees.len()).unwrap_or(u32::MAX)]
    }

    fn migrations() -> Migrations {
        Migrations::none("Orchard", 1)
    }
}

/// What an orchard reports on top of the engine's own events.
fn catalog() -> &'static EventCatalog {
    static CATALOG: OnceLock<EventCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        const ORCHARD: Category = Category::new("orchard");
        let tree = || {
            Field::required(FieldSchema::EntityId {
                kind: "tree".into(),
            })
        };
        let mut c = EventCatalog::engine();
        for (kind, summary, fields) in [
            (
                "rain.fell",
                "How much it rained today.",
                ParamSchema::new().field("amount", Field::required_int(0, 100)),
            ),
            (
                "tree.planted",
                "A tree was planted.",
                ParamSchema::new().field("tree", tree()),
            ),
            (
                "tree.bears",
                "A tree has its first fruit.",
                ParamSchema::new().field("tree", tree()),
            ),
        ] {
            c.declare(EventDef {
                kind: kind.into(),
                category: ORCHARD,
                fields,
                default_visible: true,
                summary: summary.into(),
                severity: Severity::Info,
            });
        }
        c
    })
}

/// Orchard adds no script functions, so its reference holds the engine's own.
static API: Api = Api {
    game: "Orchard",
    root: "orchard",
    aliases_from: None,
    functions: &[],
    types: &[],
    hook_points: HOOK_POINTS,
    source: "oberon/ob-api",
    command: "ob api docs",
};

const GROW_SPEC: Spec<'static> = Spec {
    values: &["seed", "days", "trees", "log"],
    switches: &[],
    optional: &[],
};

/// Orchard's own command, plugged in as any game would.
fn grow() -> Command {
    Command::new(
        "grow",
        "\
    {tool} grow [--seed <text>] [--trees <n>] [--days <n>] [--log <file>]
        Plant trees (default 8), run some days (default 20) and print the state hash; --log writes a replay log.
",
        |args| {
            let p = parse(args, &GROW_SPEC)?;
            let seed = p.one("seed").unwrap_or("orchard");
            let mut sim = Sim::<Orchard>::new(OrchardWorld::new("Orchard", seed), Pipeline::new());
            for i in 0..p.parse::<u32>("trees")?.unwrap_or(8) {
                let cmd = ob_sample::Command::Plant {
                    sort: format!("sort {i}"),
                };
                sim.submit(0, SimInput::Command { actor: None, cmd })
                    .map_err(|e| e.to_string())?;
            }
            let days = p.parse::<u32>("days")?.unwrap_or(20);
            sim.run_ticks(u64::from(days) * TICKS_PER_DAY)
                .map_err(|e| e.to_string())?;
            let trees = &sim.world().game.trees;
            let fruit: i64 = trees.iter().map(|(_, t)| t.fruit).sum();
            println!(
                "{days} day(s), {} tree(s), {fruit} fruit, state {}",
                trees.len(),
                sim.world().state_hash()
            );
            if let Some(path) = p.one("log") {
                replay::write_log::<OrchardTool>(path, &ReplayLog::record(&sim), false)?;
            }
            Ok(ExitCode::SUCCESS)
        },
    )
}

fn main() -> ExitCode {
    Tool::new(
        "ob",
        "Oberon developer tool, for the sample game Orchard",
        env!("CARGO_PKG_VERSION"),
    )
    .with(kernel::commands::<Orchard>())
    .with(replay::commands::<OrchardTool>())
    .with(content::commands::<OrchardTool>())
    .with(events::commands(catalog()))
    .with(api::commands(&API))
    .with(vec![grow()])
    .main()
}
