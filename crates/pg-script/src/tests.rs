//! `pg.actions`, and the engine's virtual machine under Playground's real API. The sandbox and hostile-pack corpus
//! lives with the machine, in `ob-script`.

use super::*;
use crate::actions::parse_action;

const ENTRY: &str = "scripts/main.luau";
const CALL_FUEL: u64 = 200_000;

fn config(caps: &[&str]) -> VmConfig {
    VmConfig::new(VmRules::of::<PlaygroundScripts>(), "test", caps, 7)
}

fn all_caps() -> Vec<&'static str> {
    vec!["read", "data", "systems"]
}

fn make(caps: &[&str], source: &str) -> Result<(LuauVm, Registrations), VmError> {
    let mut vm = LuauVm::new(config(caps))?;
    vm.load(SourceChunk {
        name: ENTRY.into(),
        source: source.into(),
    })?;
    let reg = vm.run_load_phase(ENTRY, Fuel(CALL_FUEL))?;
    Ok((vm, reg))
}

fn load_err(source: &str) -> String {
    match make(&all_caps(), source) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("expected a load failure for: {source}"),
    }
}

/// The rules are derived, so what packs may write is pinned here.
#[test]
fn packs_name_the_things_of_playground() {
    let rules = VmRules::of::<PlaygroundScripts>();
    assert_eq!(rules.kinds, ["pawn", "object", "map"]);
    let cadences: Vec<&str> = rules.cadences.iter().map(|(name, _)| *name).collect();
    assert_eq!(cadences, ["tick", "minute", "slot", "day"]);
    assert_eq!(rules.anchors.len(), 13);
    assert_eq!(rules.anchors.first(), Some(&"NeedsSystem"));
    assert_eq!(rules.anchors.last(), Some(&"Maintenance"));
}

#[test]
fn every_api_function_has_an_implementation() {
    // Installing with every capability would fail with "no implementation" for any function the API lists that
    // the host does not provide.
    LuauVm::new(config(&ob_api::CAPABILITIES)).expect("every API function must be implemented");
}

#[test]
fn a_function_cannot_be_registered_with_the_game() {
    let m = load_err("pg.actions.register({ id = 'x', summary = 's', effects = function() end })");
    assert!(m.contains("function"), "{m}");
}

const GOOD_ACTION: &str = r#"
    pg.actions.register({
        id = "stretch",
        summary = "Walk somewhere and stretch.",
        within = 1,
        restores = { { need = "energy", per_hour = 60 } },
        preconditions = {
            { kind = "need_at_most", need = "energy", value = 800 },
            { kind = "capacity", id = "moving", min = 300 },
            { kind = "company", radius = 4 },
        },
        effects = {
            { kind = "add_need", need = "energy", delta = 40 },
            { kind = "add_memory", memory_type = "chat", impact = 5, summary_key = "memory.stretch" },
        },
        interruptible = false,
    })
"#;

#[test]
fn actions_register_as_declarative_data() {
    let (_, reg) = make(&all_caps(), GOOD_ACTION).unwrap();
    assert_eq!(reg.game.len(), 1);
    assert_eq!(reg.game[0].label, "action 'stretch'");
    let a = parse_action(&reg.game[0].value).unwrap();
    assert_eq!(a.id, "stretch");
    assert_eq!(a.within, 1);
    assert!(!a.interruptible);
    assert_eq!(
        a.restores,
        vec![RestoreSpec {
            need: "energy".into(),
            per_hour: 60,
            company: false
        }]
    );
    assert_eq!(
        a.preconditions,
        vec![
            ConditionSpec::NeedAtMost {
                need: "energy".into(),
                value: 800
            },
            ConditionSpec::Capacity {
                id: "moving".into(),
                min: 300
            },
            ConditionSpec::Company { radius: 4 },
        ]
    );
    assert_eq!(a.effects.len(), 2);
    // The minimum: an id and a summary.
    let (_, reg) = make(
        &all_caps(),
        r#"pg.actions.register({ id = "loiter", summary = "Hang about." })"#,
    )
    .unwrap();
    let a = parse_action(&reg.game[0].value).unwrap();
    assert!(a.interruptible && a.effects.is_empty());
}

#[test]
fn hostile_and_mistaken_actions_are_refused_with_precise_messages() {
    let cases: &[(&str, &str)] = &[
        (
            r#"pg.actions.register({ id = "x", summary = "s", efects = {} })"#,
            "did you mean 'effects'",
        ),
        (
            r#"pg.actions.register({ id = "Bad", summary = "s" })"#,
            "lower-case",
        ),
        (
            r#"pg.actions.register({ id = "other.x", summary = "s" })"#,
            "lower-case",
        ),
        (r#"pg.actions.register({ summary = "s" })"#, "text `id`"),
        (
            r#"pg.actions.register({ id = "x", summary = "" })"#,
            "1 to 200",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = string.rep("a", 201) })"#,
            "1 to 200",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", within = 9 })"#,
            "`within`",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", within = 1.5 })"#,
            "integer",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", preconditions = { { kind = "need_at_mots", need = "a", value = 1 } } })"#,
            "did you mean 'need_at_most'",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", effects = { { kind = "set_flag" } } })"#,
            "unknown effect kind",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", effects = { { kind = "add_need", need = "a" } } })"#,
            "integer `delta`",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", effects = { { kind = "add_need", need = "a", delta = 1, pawn = "pawn_2" } } })"#,
            "no field 'pawn'",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", restores = { { need = "a", per_hour = 1, company = "yes" } } })"#,
            "true or false",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", restores = "energy" })"#,
            "must be a list",
        ),
        (
            r#"local e = {} for i = 1, 9 do e[i] = { kind = "add_need", need = "a", delta = 1 } end
            pg.actions.register({ id = "x", summary = "s", effects = e })"#,
            "at most 8",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s" }) pg.actions.register({ id = "x", summary = "t" })"#,
            "registered twice",
        ),
        (
            r#"pg.actions.register({ id = "x", summary = "s", effects = function() end })"#,
            "",
        ),
    ];
    for (source, needle) in cases {
        let m = load_err(source);
        assert!(m.contains(needle), "{source}\n=> {m}");
    }
}

#[test]
fn the_new_registries_are_gated_by_capability() {
    // `data` may read events but not add actions; `systems` alone may add actions but not read events.
    let mut vm = LuauVm::new(config(&["data"])).unwrap();
    vm.load(SourceChunk {
        name: ENTRY.into(),
        source: "assert(pg.actions == nil and eng.events.on ~= nil and pg.events == nil)".into(),
    })
    .unwrap();
    vm.run_load_phase(ENTRY, Fuel(CALL_FUEL)).unwrap();
    let mut vm = LuauVm::new(config(&["systems"])).unwrap();
    vm.load(SourceChunk {
        name: ENTRY.into(),
        source: "assert(eng.events == nil and pg.actions.register ~= nil and eng.actions == nil)"
            .into(),
    })
    .unwrap();
    vm.run_load_phase(ENTRY, Fuel(CALL_FUEL)).unwrap();
}

// ---- a pack that uses everything --------------------------------------------------------------------------------------

#[test]
fn the_blueprint_example_pack_registers_everything() {
    let (_, reg) = make(&all_caps(), r#"
        --!strict
        pg.components.register({ name = "caffeine", applies_to = { "pawn" }, fields = { level = pg.field.int(0, 1000, 0) } })
        pg.systems.register({ id = "caffeine_decay", cadence = "minute", after = "NeedsSystem",
            query = { kind = "pawn", with = { "caffeine" } }, writes = { "caffeine" },
            run = function(ctx, pawn)
                local level = pawn:get("caffeine").level
                if level > 0 then ctx.cmd:set_field(pawn.id, "caffeine", "level", math.max(0, level - 5)) end
            end })
        pg.hooks.on("movement.speed_modifier", function(ctx)
            local c = ctx.pawn:get("caffeine")
            if c and c.level > 200 then return 1200 end
            return 1000
        end)
    "#).unwrap();
    assert_eq!(reg.components.len(), 1);
    assert_eq!(reg.systems[0].after.as_deref(), Some("NeedsSystem"));
    assert_eq!(reg.systems[0].with, vec!["caffeine".to_string()]);
    assert_eq!(reg.systems[0].writes, vec!["caffeine".to_string()]);
    assert_eq!(reg.hooks[0].point, "movement.speed_modifier");
}
