//! API 0.2 end to end (Stage 2.6): pack actions in the closed registry, the commitment hook's plumbing,
//! events read by pack handlers through the built-in EventSystem, the wall-clock watchdog recorded as an
//! input, and the hostile corpus against the new surface. Real packs go through the pack loader and run in a
//! generated town on the real pipeline; every run is checked under the VM-reload variant.

use ob_content::{ActionId, ComponentRegistry, DirPack, Limits, MemoryPack, Origin};
use pg_core::commands::Command;
use pg_core::content::{load_pack, ContentSet};
use pg_core::id::{EntityId, Kind};
use pg_core::input::{KernelCommand, SimInput};
use pg_core::pipeline::{Event, Pipeline, TownPipeline};
use pg_core::sim::{Sim, SimSnapshot};
use pg_core::world::WorldState;
use pg_script::host::{attach, install, ScriptHost, ScriptLimits, ScriptPackInput};
use pg_script::{
    Cadence, CallResult, Fuel, HandlerId, Registrations, ScriptVm, SourceChunk, SystemSpec, Val,
    VmConfig, VmError,
};
use std::sync::{Arc, Mutex};

const DAY: u64 = 14_400;

fn root(p: &str) -> String {
    format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))
}

fn base() -> pg_core::content::LoadedPack {
    load_pack(&DirPack::new(root("data/base")), &Limits::default()).unwrap()
}

/// A pack with a manifest, an entry script and optional data files.
fn pack(
    id: &str,
    caps: &str,
    script: &str,
    files: &[(&str, &str)],
) -> pg_core::content::LoadedPack {
    let mut p = MemoryPack::new()
        .with(
            "pack.json",
            &format!(
                r#"{{"id":"{id}","name":"{id}","version":"0.1.0","api":">=0.2 <0.3","capabilities":{caps},"entry":"scripts/main.luau","depends":[{{"id":"base","version":">=0.1"}}]}}"#
            ),
        )
        .with("scripts/main.luau", script);
    for (path, text) in files {
        p = p.with(path, text);
    }
    load_pack(&p, &Limits::default()).unwrap_or_else(|r| panic!("{id}: {r}"))
}

fn set(packs: Vec<pg_core::content::LoadedPack>) -> Arc<ContentSet> {
    let mut all = vec![base()];
    all.extend(packs);
    Arc::new(ContentSet::build(all, ComponentRegistry::builtin()).unwrap_or_else(|r| panic!("{r}")))
}

fn inputs(c: &ContentSet) -> Vec<ScriptPackInput> {
    c.script_packs()
        .iter()
        .map(ScriptPackInput::from_content)
        .collect()
}

struct Rig {
    sim: Sim,
    host: Arc<Mutex<ScriptHost>>,
}

/// Builds a sim the way the runtime does: script host first (its actions join the registry), then content.
fn rebuild(c: &Arc<ContentSet>, snap: SimSnapshot) -> Rig {
    let mut p = Pipeline::new();
    let (host, hooks) = attach(
        &inputs(c),
        snap.world.seed().0,
        ScriptLimits::default(),
        &mut p,
    )
    .unwrap();
    let mut sim = Sim::restore(snap, p).with_content(Arc::clone(c));
    sim.set_hooks(Some(Box::new(hooks)));
    Rig { sim, host }
}

fn cmd(c: Command) -> SimInput {
    SimInput::Command {
        actor: None,
        cmd: c,
    }
}

/// A generated town of `residents`.
fn town(c: &Arc<ContentSet>, residents: u32) -> Rig {
    let mut r = rebuild(
        c,
        SimSnapshot {
            world: WorldState::new("Api02", "api02-seed"),
            pending: Vec::new(),
            next_seq: 0,
        },
    );
    r.sim
        .submit(
            0,
            cmd(Command::GenerateTown {
                w: 48,
                h: 36,
                water: 10,
                residents,
                tone: "standard".into(),
            }),
        )
        .unwrap();
    r
}

fn run(sim: &mut Sim, ticks: u64) -> Vec<Event> {
    let mut out = Vec::new();
    for _ in 0..ticks {
        out.extend(sim.step().unwrap().events);
    }
    out
}

fn of<'a>(events: &'a [Event], kind: &str) -> Vec<&'a Event> {
    events.iter().filter(|e| e.kind == kind).collect()
}

fn lock(h: &Mutex<ScriptHost>) -> std::sync::MutexGuard<'_, ScriptHost> {
    h.lock().unwrap()
}

// ---- the sample pack: an action that always works, one that never may start, and a tally of failures -------

/// Everyone is a "picky" barista: work needs a companion on the very same tile (so it can never start), and
/// free time is mostly spent stretching.
const PICKY_OCCUPATIONS: &str = r#"[
  {
    "id": "barista",
    "name_key": "occupation.barista",
    "weight": 1000,
    "open_weight": 1,
    "duties": [
      { "activity": "picky.work", "place": "workplace", "start": 480, "minutes": 240, "min_minutes": 120, "shift_earlier": 0, "shift_later": 0 }
    ],
    "leisure": [
      { "activity": "picky.stretch", "place": "anywhere", "minutes": 60, "weight": 50 }
    ]
  }
]"#;

const PICKY_SCRIPT: &str = r#"
eng.components.register({ name = "tally", applies_to = { "pawn" }, fields = { failed = eng.field.int(0, 100000, 0), stretched = eng.field.int(0, 100000, 0) } })

pg.actions.register({
    id = "work",
    summary = "Work, but only shoulder to shoulder.",
    preconditions = { { kind = "company", radius = 0 } },
})

pg.actions.register({
    id = "stretch",
    summary = "Walk somewhere and stretch.",
    within = 1,
    restores = { { need = "energy", per_hour = 30 } },
    effects = { { kind = "add_need", need = "energy", delta = 10 } },
})

eng.events.on("task.failed", function(ctx, e)
    if ctx.pawn ~= nil then
        ctx.cmd:set_field(ctx.pawn.id, "tally", "failed", ctx.pawn:get("tally").failed + 1)
    end
end)

eng.events.on("task.started", function(ctx, e)
    if ctx.pawn ~= nil and e.detail.action == "picky.stretch" then
        ctx.cmd:set_field(ctx.pawn.id, "tally", "stretched", ctx.pawn:get("tally").stretched + 1)
    end
end)
"#;

fn picky() -> Arc<ContentSet> {
    set(vec![pack(
        "picky",
        r#"["data","systems"]"#,
        PICKY_SCRIPT,
        &[("data/game/occupations.json", PICKY_OCCUPATIONS)],
    )])
}

fn tally(sim: &Sim, host: &Mutex<ScriptHost>, pawn: EntityId, field: &str) -> i64 {
    let h = lock(host);
    let def = h.schemas().get("picky.tally").expect("declared");
    sim.world()
        .ext
        .fields_of(def, pawn)
        .get(field)
        .copied()
        .unwrap_or(0)
}

#[test]
fn a_pack_action_joins_the_closed_registry_and_runs() {
    let c = picky();
    let mut r = town(&c, 8);
    assert!(
        lock(&r.host).failures().is_empty(),
        "{:?}",
        lock(&r.host).failures()
    );
    let reg = r.sim.pipeline().actions();
    assert!(reg.is_frozen());
    let stretch = reg
        .get(&ActionId::new("picky.stretch").unwrap())
        .expect("registered");
    assert!(matches!(&stretch.origin, Origin::Pack(p) if p.as_str() == "picky"));
    assert!(
        !stretch.ai_proposable,
        "only with the ai capability (Stage 10)"
    );
    assert!(
        reg.get(&ActionId::new("idle_at").unwrap()).is_some(),
        "built-ins stay"
    );
    let events = run(&mut r.sim, DAY + 600);
    let started: Vec<_> = of(&events, "task.started")
        .into_iter()
        .filter(|e| e.detail.get("action").and_then(|a| a.as_str()) == Some("picky.stretch"))
        .collect();
    assert!(!started.is_empty(), "residents stretch in their free time");
}

#[test]
fn a_pack_action_that_fails_its_precondition_is_attributed_to_the_pack() {
    let c = picky();
    let mut r = town(&c, 8);
    let events = run(&mut r.sim, DAY + 600);
    let failed: Vec<_> = of(&events, "task.failed")
        .into_iter()
        .filter(|e| {
            e.detail
                .get("reason")
                .and_then(|r| r.get("code"))
                .and_then(|c| c.as_str())
                == Some("pack_precondition_failed")
        })
        .collect();
    assert!(!failed.is_empty(), "work can never start");
    for e in &failed {
        let params = e
            .detail
            .get("reason")
            .and_then(|r| r.get("params"))
            .unwrap();
        assert_eq!(params.get("pack").and_then(|p| p.as_str()), Some("picky"));
        assert_eq!(
            params.get("action").and_then(|p| p.as_str()),
            Some("picky.work")
        );
        let explain = e.detail.get("explain").and_then(|x| x.as_str()).unwrap();
        assert!(
            explain.starts_with("The picky pack's action picky.work could not start"),
            "{explain}"
        );
    }
}

#[test]
fn event_handlers_see_every_event_of_their_kind_exactly_once() {
    let c = picky();
    let mut r = town(&c, 8);
    let events = run(&mut r.sim, DAY + 600);
    let pawns: Vec<EntityId> = r.sim.world().game.pawns.iter().map(|(id, _)| id).collect();
    assert!(!pawns.is_empty());
    let mut total = 0;
    for p in pawns {
        let id = p.to_string();
        let failed = of(&events, "task.failed")
            .iter()
            .filter(|e| e.detail.get("pawn").and_then(|x| x.as_str()) == Some(id.as_str()))
            .count() as i64;
        let stretched = of(&events, "task.started")
            .iter()
            .filter(|e| {
                e.detail.get("pawn").and_then(|x| x.as_str()) == Some(id.as_str())
                    && e.detail.get("action").and_then(|a| a.as_str()) == Some("picky.stretch")
            })
            .count() as i64;
        assert_eq!(tally(&r.sim, &r.host, p, "failed"), failed, "{id}");
        assert_eq!(tally(&r.sim, &r.host, p, "stretched"), stretched, "{id}");
        total += failed;
    }
    assert!(total > 0);
    assert!(
        of(&events, "script.error").is_empty(),
        "{:?}",
        of(&events, "script.error")
    );
}

#[test]
fn golden_replay_with_vm_reload_is_identical() {
    let c = picky();
    // Straight through.
    let mut straight = town(&c, 8);
    run(&mut straight.sim, 2 * DAY);
    let want = straight.sim.world().state_hash();
    // Every VM rebuilt every quarter day, mid-slot, from a snapshot.
    let mut r = town(&c, 8);
    let mut done = 0;
    while done < 2 * DAY {
        let step = (DAY / 4 + 7).min(2 * DAY - done);
        run(&mut r.sim, step);
        done += step;
        r = rebuild(&c, r.sim.snapshot());
    }
    assert_eq!(r.sim.world().state_hash(), want);
    // And the same run again gives the same hash.
    let mut again = town(&c, 8);
    run(&mut again.sim, 2 * DAY);
    assert_eq!(again.sim.world().state_hash(), want);
}

#[test]
fn safe_mode_leaves_pack_actions_out_and_the_world_carries_on() {
    let c = picky();
    // No script host at all: the pack's occupations name actions nobody registered.
    let mut sim = Sim::new(WorldState::new("Api02", "api02-seed"), Pipeline::new())
        .with_content(Arc::clone(&c));
    sim.submit(
        0,
        cmd(Command::GenerateTown {
            w: 48,
            h: 36,
            water: 10,
            residents: 6,
            tone: "standard".into(),
        }),
    )
    .unwrap();
    let events = run(&mut sim, DAY / 2);
    assert!(sim
        .pipeline()
        .actions()
        .get(&ActionId::new("picky.work").unwrap())
        .is_none());
    assert!(of(&events, "task.failed").iter().any(|e| {
        e.detail
            .get("reason")
            .and_then(|r| r.get("code"))
            .and_then(|c| c.as_str())
            == Some("unknown_action")
    }));
}

// ---- hostile corpus against the new surface ---------------------------------------------------------------

fn failure_of(script: &str, caps: &str) -> String {
    let c = set(vec![pack("bad", caps, script, &[])]);
    let r = town(&c, 2);
    let h = lock(&r.host);
    assert!(h.active_packs().iter().all(|p| *p != "bad"), "{script}");
    h.failures()
        .first()
        .map(|f| f.message.clone())
        .unwrap_or_default()
}

#[test]
fn bad_registrations_quarantine_the_pack_at_load_and_leave_no_trace() {
    for (script, needle) in [
        (
            r#"pg.actions.register({ id = "x", summary = "s", restores = { { need = "energy", per_hour = 999999 } } })"#,
            "points per hour",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", effects = { { kind = "add_need", need = "energy", delta = 5000 } } })"#,
            "need change",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", preconditions = { { kind = "company", radius = 99 } } })"#,
            "radius",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", preconditions = { { kind = "need_at_most", need = "energy", value = -1 } } })"#,
            "0..=1000",
        ),
        (
            r#"eng.events.on("task.faild", function() end)"#,
            "did you mean 'task.failed'",
        ),
        (
            r#"eng.events.on("script.error", function() end)"#,
            "pack diagnostics",
        ),
        (
            r#"eng.events.on("script.quarantined", function() end)"#,
            "pack diagnostics",
        ),
    ] {
        let m = failure_of(script, r#"["data","systems"]"#);
        assert!(m.contains(needle), "{script}\n=> {m}");
    }
    // Without `systems`, `pg.actions` does not exist at all.
    let m = failure_of(
        r#"pg.actions.register({ id = "x", summary = "s" })"#,
        r#"["data"]"#,
    );
    assert!(m.contains("actions") || m.contains("nil"), "{m}");
}

#[test]
fn a_misbehaving_event_handler_hurts_only_its_own_pack() {
    let c = set(vec![
        pack(
            "spinner",
            r#"["data"]"#,
            r#"eng.events.on("task.started", function() while true do end end)"#,
            &[],
        ),
        pack(
            "meddler",
            r#"["data"]"#,
            r#"eng.events.on("task.started", function(ctx, e) ctx.cmd:set_field(e.detail.pawn, "picky.tally", "failed", 5) end)"#,
            &[],
        ),
    ]);
    let mut r = town(&c, 6);
    let events = run(&mut r.sim, DAY / 2);
    assert!(
        r.sim.world().ext.is_quarantined("spinner"),
        "out of fuel three times"
    );
    assert!(of(&events, "script.error")
        .iter()
        .any(|e| { e.detail.get("point").and_then(|p| p.as_str()) == Some("event task.started") }));
    assert!(
        of(&events, "input_rejected").iter().any(|e| {
            e.detail
                .get("reason")
                .and_then(|x| x.as_str())
                .is_some_and(|m| m.starts_with("meddler:") && m.contains("event task.started"))
        }),
        "writing another pack's component is refused and attributed"
    );
    assert!(
        !r.sim.world().ext.is_quarantined("meddler"),
        "a refused write is not a script error"
    );
    assert!(
        !of(&events, "task.started").is_empty(),
        "the town carries on"
    );
}

// ---- the wall-clock watchdog (DF-019) -----------------------------------------------------------------------

/// A VM whose only system takes `sleep_ms` of wall-clock time per call and otherwise does nothing.
struct Sleepy {
    sleep_ms: u64,
}

impl ScriptVm for Sleepy {
    fn load(&mut self, _chunk: SourceChunk) -> Result<(), VmError> {
        Ok(())
    }
    fn run_load_phase(&mut self, _entry: &str, _fuel: Fuel) -> Result<Registrations, VmError> {
        Ok(Registrations {
            systems: vec![SystemSpec {
                id: "spin".into(),
                cadence: Cadence::At(pg_core::time::MINUTE),
                after: None,
                kind: "pawn".into(),
                with: Vec::new(),
                writes: Vec::new(),
                handler: HandlerId(0),
            }],
            ..Registrations::default()
        })
    }
    fn call(&mut self, _h: HandlerId, _args: &Val, _fuel: Fuel) -> Result<CallResult, VmError> {
        std::thread::sleep(std::time::Duration::from_millis(self.sleep_ms));
        Ok(CallResult {
            value: Val::Nil,
            commands: Vec::new(),
            fuel: 1,
            log: Vec::new(),
        })
    }
    fn call_batch(
        &mut self,
        h: HandlerId,
        args: &[Val],
        fuel: Fuel,
    ) -> Vec<Result<CallResult, VmError>> {
        args.iter().map(|a| self.call(h, a, fuel)).collect()
    }
    fn fuel_used(&self) -> u64 {
        0
    }
    fn memory_used(&self) -> usize {
        0
    }
    fn set_memory_limit(&mut self, _bytes: usize) {}
}

fn sleepy_sim(c: &Arc<ContentSet>, snap: SimSnapshot, sleep_ms: u64, watchdog_ms: u64) -> Sim {
    let limits = ScriptLimits {
        watchdog_ms,
        ..ScriptLimits::default()
    };
    let packs = vec![ScriptPackInput {
        id: "slowpoke".into(),
        version: "0.1.0".into(),
        hash: "x".into(),
        capabilities: vec!["systems".into()],
        entry: "scripts/main.luau".into(),
        sources: Default::default(),
    }];
    let factory = move |_cfg: VmConfig| -> Result<Box<dyn ScriptVm>, VmError> {
        Ok(Box::new(Sleepy { sleep_ms }))
    };
    let host = Arc::new(Mutex::new(ScriptHost::with_factory(
        &packs, 1, limits, &factory,
    )));
    let mut p = Pipeline::new();
    let hooks = install(&host, &mut p).unwrap();
    let mut sim = Sim::restore(snap, p).with_content(Arc::clone(c));
    sim.set_hooks(Some(Box::new(hooks)));
    sim
}

#[test]
fn a_watchdog_trip_becomes_a_recorded_input_and_replays_without_a_clock() {
    let c = set(Vec::new());
    let start = SimSnapshot {
        world: WorldState::new("Api02", "watchdog"),
        pending: vec![],
        next_seq: 0,
    };
    let mut sim = sleepy_sim(&c, start.clone(), 3, 1);
    sim.submit(
        0,
        cmd(Command::DevCreateMap {
            w: 12,
            h: 12,
            style: 0,
        }),
    )
    .unwrap();
    sim.submit(
        0,
        cmd(Command::DevSpawnPawn {
            map: EntityId::new(Kind::Map, 1),
            at: None,
            name: "Ann".into(),
        }),
    )
    .unwrap();
    // Step the way the runtime's loop does: collect trips after each tick, record them for the next.
    let mut trips = 0;
    for _ in 0..40 {
        sim.step().unwrap();
        for o in sim.take_overruns() {
            trips += 1;
            assert_eq!(o.pack, "slowpoke");
            assert!(o.reason.contains("system slowpoke.spin"), "{}", o.reason);
            let at = sim.world().clock.tick() + 1;
            sim.submit(
                at,
                SimInput::Kernel {
                    actor: None,
                    cmd: KernelCommand::QuarantinePack {
                        pack: o.pack,
                        reason: o.reason,
                    },
                },
            )
            .unwrap();
        }
    }
    assert_eq!(trips, 1, "each pack trips once");
    assert!(sim.world().ext.is_quarantined("slowpoke"));
    let want = sim.world().state_hash();
    let log: Vec<_> = sim.applied_inputs().to_vec();
    // Replay the log with the watchdog switched off and a fast VM: the quarantine comes from the input.
    let mut replay = sleepy_sim(&c, start, 0, 0);
    for i in log {
        replay.submit(i.tick, i.input).unwrap();
    }
    replay.run_ticks(40).unwrap();
    assert!(replay.take_overruns().is_empty());
    assert_eq!(replay.world().state_hash(), want);
}

#[test]
fn a_fast_pack_never_trips_the_watchdog() {
    let c = picky();
    let mut r = town(&c, 4);
    run(&mut r.sim, 600);
    assert!(r.sim.take_overruns().is_empty());
}
