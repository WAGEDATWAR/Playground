//! The script host drives a game that is not Playground: `ob-sample`'s Orchard, which has trees instead of pawns,
//! dawns and seasons instead of minutes and slots, a root table of its own and no names from API 0.1.

use ob_api::{Api, ApiFn, ApiType, Phase, ENGINE_TYPES};
use ob_content::events::{Category, EventCatalog, EventDef};
use ob_content::schema::{Field, ParamSchema};
use ob_host::console::Severity;
use ob_kernel::event::Event;
use ob_kernel::id::{EntityId, KindId};
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::sim::{Sim, SimSnapshot};
use ob_kernel::world::World;
use ob_sample::{Command, Orchard, OrchardWorld, Sky, HOOK_POINTS, TICKS_PER_DAY, TREE};
use ob_script::host::{attach, ScriptHost, ScriptLimits, ScriptPackInput};
use ob_script::{parse, GameSpec, ScriptBinding, Val, VmRules};
use std::sync::{Arc, Mutex, OnceLock};

const API: Api = Api {
    game: "Orchard",
    root: "orchard",
    aliases_from: None,
    functions: &[ApiFn {
        root: "orchard",
        module: "sorts",
        name: "register",
        capability: Some("data"),
        phase: Phase::Load,
        since: "0.2",
        deprecated_in: None,
        signature: "({ id: string }) -> ()",
        summary: "Adds a sort of tree.",
    }],
    types: &[
        ApiType {
            name: "Entity",
            definition: "{ id: string, kind: string, height: number }",
        },
        ApiType {
            name: "Context",
            definition: "{ tick: number, season: number, cmd: CommandBuffer }",
        },
        ApiType {
            name: "EventContext",
            definition: "{ tick: number, season: number, cmd: CommandBuffer, tree: Entity? }",
        },
    ],
    hook_points: HOOK_POINTS,
    source: "",
    command: "",
};

struct OrchardScripts;

impl ScriptBinding for OrchardScripts {
    type Game = Orchard;
    type Registration = String;
    const SUBJECT: &'static str = "tree";

    fn api() -> &'static Api {
        static STATIC: Api = API;
        &STATIC
    }

    fn kinds() -> &'static [(&'static str, KindId)] {
        &[("tree", TREE)]
    }

    fn entities(world: &OrchardWorld, _kind: KindId) -> Vec<EntityId> {
        world.game.trees.iter().map(|(id, _)| id).collect()
    }

    fn entity_fields(world: &OrchardWorld, entity: EntityId) -> Vec<(&'static str, Val)> {
        let tree = world.game.trees.get(entity);
        tree.map(|t| ("height", Val::Int(t.height)))
            .into_iter()
            .collect()
    }

    fn calendar_fields(now: &Sky) -> Vec<(&'static str, Val)> {
        vec![("season", Val::Int(now.season as i64))]
    }

    fn event_subject(world: &OrchardWorld, event: &Event) -> Option<EntityId> {
        let id = EntityId::parse(
            <Orchard as ob_kernel::game::Game>::kinds(),
            event.detail.get("tree")?.as_str()?,
        );
        id.ok().filter(|id| world.game.trees.contains(*id))
    }

    fn events() -> &'static EventCatalog {
        static EVENTS: OnceLock<EventCatalog> = OnceLock::new();
        EVENTS.get_or_init(|| {
            let mut c = EventCatalog::engine();
            for kind in ["tree.planted", "tree.bears"] {
                c.declare(EventDef {
                    kind: kind.into(),
                    category: Category::new("trees"),
                    fields: ParamSchema::new().field("tree", Field::required_text(64)),
                    default_visible: true,
                    summary: String::new(),
                    severity: Severity::Info,
                });
            }
            c
        })
    }

    fn check(_: &ApiFn, value: &Val) -> Result<String, String> {
        let items = parse::entries(value, "a sort", &["id"])?;
        Ok(format!(
            "sort '{}'",
            parse::text_field(&items, "id", "a sort")?
        ))
    }

    fn convert(pack: &str, spec: &GameSpec) -> Result<String, String> {
        let id = spec.value.get("id").and_then(Val::as_str);
        Ok(format!("{pack}.{}", id.unwrap_or_default()))
    }

    fn check_all(all: &[String]) -> Result<(), String> {
        match all.iter().find(|s| s.ends_with(".weed")) {
            Some(weed) => Err(format!("{weed} is not a tree")),
            None => Ok(()),
        }
    }
}

type Host = Arc<Mutex<ScriptHost<OrchardScripts>>>;

fn pack(id: &str, script: &str) -> ScriptPackInput {
    ScriptPackInput {
        id: id.into(),
        version: "1".into(),
        hash: "x".into(),
        capabilities: vec!["data".into(), "systems".into()],
        entry: "main.luau".into(),
        sources: [("main.luau".to_owned(), script.to_owned())].into(),
    }
}

fn start(packs: &[ScriptPackInput], snapshot: SimSnapshot<Orchard>) -> (Sim<Orchard>, Host) {
    let mut pipeline = Pipeline::new();
    let seed = snapshot.world.seed().0;
    let (host, hooks) = attach(packs, seed, ScriptLimits::default(), &mut pipeline).unwrap();
    let mut sim = Sim::restore(snapshot, pipeline);
    sim.set_hooks(Some(Box::new(hooks)));
    (sim, host)
}

fn orchard(packs: &[ScriptPackInput]) -> (Sim<Orchard>, Host) {
    let world: World<Orchard> = OrchardWorld::new("Orchard", "apples");
    let (mut sim, host) = start(
        packs,
        SimSnapshot {
            world,
            pending: Vec::new(),
            next_seq: 0,
        },
    );
    for (tick, sort) in [(0, "apple"), (70, "pear")] {
        let cmd = Command::Plant { sort: sort.into() };
        sim.submit(tick, SimInput::Command { actor: None, cmd })
            .unwrap();
    }
    (sim, host)
}

fn step(sim: &mut Sim<Orchard>, ticks: u64) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| sim.step().unwrap().events)
        .collect()
}

/// A component, a system on Orchard's own calendar, a hook, an event handler and the game's own function.
const GARDENER: &str = r#"
    assert(pg == nil and orchard.rand == nil and eng.rand ~= nil)
    orchard.sorts.register({ id = "quince" })
    eng.components.register({ name = "care", applies_to = { "tree" }, fields = {
        dawns = eng.field.int(0, 1000, 0), season = eng.field.int(0, 1000, 0), fruit = eng.field.int(0, 1, 0) } })
    eng.systems.register({ id = "tend", cadence = "dawn", after = "Growth", query = { kind = "tree" }, writes = { "care" },
        run = function(ctx, tree)
            assert(ctx.day == nil and tree.kind == "tree" and tree.height >= 0)
            ctx.cmd:set_field(tree.id, "care", "dawns", tree:get("care").dawns + 1)
            ctx.cmd:set_field(tree.id, "care", "season", ctx.season)
        end })
    eng.hooks.on("tree.growth", function(ctx)
        return if ctx.tree:get("care").dawns > 1 then 40 else 20
    end)
    eng.events.on("tree.bears", function(ctx, e)
        ctx.cmd:set_field(e.detail.tree, "care", "fruit", if ctx.tree.id == e.detail.tree then 1 else 0)
    end)
"#;

#[test]
fn the_api_is_well_formed_and_the_rules_come_from_the_game() {
    assert_eq!(API.problems(), Vec::<String>::new());
    assert!(!ENGINE_TYPES.is_empty());
    let rules = VmRules::of::<OrchardScripts>();
    let cadences: Vec<_> = rules.cadences.iter().map(|(name, _)| *name).collect();
    assert_eq!(cadences, ["tick", "dawn", "season"]);
    assert_eq!(rules.anchors, ["Weather", "Growth", "Packs"]);
    assert_eq!(rules.kinds, ["tree"]);
}

#[test]
fn a_pack_tends_trees() {
    let (mut sim, host) = orchard(&[pack("gardener", GARDENER)]);
    let events = step(&mut sim, 6 * TICKS_PER_DAY);
    let host = host.lock().unwrap();
    assert!(host.failures().is_empty(), "{:?}", host.failures());
    assert_eq!(host.registrations(), ["gardener.quince"]);
    assert!(
        events.iter().all(|e| !e.kind.starts_with("script.")),
        "{events:?}"
    );
    let first = EntityId::new(TREE, 1);
    let care = host.schemas().get("gardener.care").unwrap();
    let fields: Vec<(String, i64)> = sim.world().ext.fields_of(care, first).into_iter().collect();
    assert_eq!(
        fields,
        [
            ("dawns".to_owned(), 6),
            ("fruit".to_owned(), 1),
            ("season".to_owned(), 1)
        ]
    );
    drop(host);
    // The hook makes trees grow faster than they do alone.
    let (mut alone, _) = orchard(&[]);
    step(&mut alone, 3 * TICKS_PER_DAY);
    let (mut tended, _) = orchard(&[pack("gardener", GARDENER)]);
    step(&mut tended, 3 * TICKS_PER_DAY);
    let height = |s: &Sim<Orchard>| s.world().game.trees.get(first).unwrap().height;
    assert!(height(&tended) > height(&alone));
    // The inspector's questions work here too.
    let parts = sim.pack_components(first);
    assert_eq!(
        parts[0].changed_by,
        ["system gardener.tend", "event tree.bears"]
    );
}

#[test]
fn rebuilding_the_host_at_any_tick_changes_nothing() {
    let packs = [pack("gardener", GARDENER)];
    let (mut straight, _) = orchard(&packs);
    step(&mut straight, 10 * TICKS_PER_DAY);
    let (mut sim, _) = orchard(&packs);
    for _ in 0..10 * TICKS_PER_DAY / 37 {
        step(&mut sim, 37);
        sim = start(&packs, sim.snapshot()).0;
    }
    step(&mut sim, 10 * TICKS_PER_DAY % 37);
    assert_eq!(sim.world().state_hash(), straight.world().state_hash());
}

#[test]
fn a_bad_pack_hurts_only_itself() {
    let load = |script: &str| {
        let (_, host) = orchard(&[pack("bad", script), pack("gardener", GARDENER)]);
        let host = host.lock().unwrap();
        assert_eq!(host.active_packs(), ["gardener"], "{script}");
        host.failures()[0].message.clone()
    };
    for (script, needle) in [
        (
            r#"orchard.sorts.register({ id = "weed" })"#,
            "bad.weed is not a tree",
        ),
        (
            r#"orchard.sorts.register({ ids = "x" })"#,
            "did you mean 'id'",
        ),
        (
            r#"eng.events.on("tree.bear", function() end)"#,
            "did you mean 'tree.bears'",
        ),
        (
            r#"eng.systems.register({ id = "x", cadence = "day", query = { kind = "tree" }, run = function() end })"#,
            "known: tick, dawn, season",
        ),
        (
            r#"eng.components.register({ name = "x", applies_to = { "pawn" }, fields = { a = eng.field.int(0, 1, 0) } })"#,
            "known: tree",
        ),
        ("local _ = pg.rand", "nil"),
    ] {
        let m = load(script);
        assert!(m.contains(needle), "{script}\n=> {m}");
    }
    // A pack that keeps failing while the game runs is quarantined, in the world, and the orchard carries on.
    let broken = r#"eng.systems.register({ id = "x", cadence = "dawn", query = { kind = "tree" }, run = function() error("no") end })"#;
    let (mut sim, _) = orchard(&[pack("broken", broken), pack("gardener", GARDENER)]);
    let events = step(&mut sim, 6 * TICKS_PER_DAY);
    assert!(events.iter().any(|e| e.kind == "script.quarantined"));
    assert!(sim.world().ext.is_quarantined("broken"));
    assert!(!sim.world().ext.is_quarantined("gardener"));
}
