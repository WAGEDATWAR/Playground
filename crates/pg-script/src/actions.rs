//! `pg.actions.register` (API 0.2): reading what a pack wrote, and turning it into an entry of the closed action
//! registry.

use ob_content::schema::{Field, FieldSchema, ParamSchema};
use ob_content::{ActionId, Origin, PackId};
use ob_script::parse::{
    bool_field, entries, field, int_field, is_name, kind_of_entry, list_of, text_field,
};
use ob_script::Val;
use pg_core::action::{ActionDef, Restore, StepTemplate};
use pg_core::effects::{Effect, Precondition};

/// At most this many of each list in an action (the core's own bound, `effects::MAX_PER_ACTION`).
const MAX_ACTION_LIST: usize = 8;
/// How far from the `at` tile a pack action may count as arrived.
const MAX_WITHIN: i64 = 8;
const CONDITION_KINDS: [&str; 4] = ["need_at_most", "need_at_least", "capacity", "company"];
const EFFECT_KINDS: [&str; 2] = ["add_need", "add_memory"];

/// A need an action restores while it is performed (API 0.2, `pg.actions.register`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreSpec {
    pub need: String,
    pub per_hour: i64,
    pub company: bool,
}

/// A declarative precondition, checked by the engine when the task starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConditionSpec {
    NeedAtMost { need: String, value: i64 },
    NeedAtLeast { need: String, value: i64 },
    Capacity { id: String, min: i64 },
    Company { radius: i64 },
}

/// A declarative effect, applied by the engine when the task finishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionEffectSpec {
    AddNeed {
        need: String,
        delta: i64,
    },
    AddMemory {
        memory_type: String,
        impact: i64,
        summary_key: String,
    },
}

/// A pack action as registered (API 0.2). Its id is the short name; the registry stores `<pack>.<id>`. Every
/// pack action has the shape occupations use: walk to the `at` tile (stopping within `within` tiles) and
/// stay for the reservation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: String,
    pub summary: String,
    pub within: u32,
    pub restores: Vec<RestoreSpec>,
    pub preconditions: Vec<ConditionSpec>,
    pub effects: Vec<ActionEffectSpec>,
    pub interruptible: bool,
}

/// Reads the table a pack passed. Shape and types are checked here, with hints; ranges, need names and
/// memory types are checked by the core when the host registers the action (and again when it runs).
pub(crate) fn parse_action(v: &Val) -> Result<ActionSpec, String> {
    let items = entries(
        v,
        "an action",
        &[
            "id",
            "summary",
            "within",
            "restores",
            "preconditions",
            "effects",
            "interruptible",
        ],
    )?;
    let id = text_field(&items, "id", "an action")?;
    if !is_name(&id, 48) {
        return Err(format!(
            "action id '{id}' must be lower-case letters, digits and underscores, starting with a letter (the pack's id is added in front)"
        ));
    }
    let summary = text_field(&items, "summary", "an action")?;
    if summary.trim().is_empty() || summary.chars().count() > 200 {
        return Err("an action's `summary` must be 1 to 200 characters".to_owned());
    }
    let within = match field(&items, "within") {
        None | Some(Val::Nil) => 0,
        Some(Val::Int(w)) if (0..=MAX_WITHIN).contains(w) => *w as u32,
        Some(_) => {
            return Err(format!(
                "`within` must be an integer from 0 to {MAX_WITHIN} (tiles)"
            ))
        }
    };
    let mut restores = Vec::new();
    for r in list_of(field(&items, "restores"), "`restores`")? {
        let f = entries(r, "a restore", &["need", "per_hour", "company"])?;
        restores.push(RestoreSpec {
            need: text_field(&f, "need", "a restore")?,
            per_hour: int_field(&f, "per_hour", "a restore")?,
            company: bool_field(&f, "company", false, "a restore")?,
        });
    }
    let mut preconditions = Vec::new();
    for c in list_of(field(&items, "preconditions"), "`preconditions`")? {
        let f = entries(
            c,
            "a precondition",
            &["kind", "need", "value", "id", "min", "radius"],
        )?;
        let what = "a precondition";
        preconditions.push(match kind_of_entry(&f, &CONDITION_KINDS, "precondition")? {
            "need_at_most" => ConditionSpec::NeedAtMost {
                need: text_field(&f, "need", what)?,
                value: int_field(&f, "value", what)?,
            },
            "need_at_least" => ConditionSpec::NeedAtLeast {
                need: text_field(&f, "need", what)?,
                value: int_field(&f, "value", what)?,
            },
            "capacity" => ConditionSpec::Capacity {
                id: text_field(&f, "id", what)?,
                min: int_field(&f, "min", what)?,
            },
            _ => ConditionSpec::Company {
                radius: int_field(&f, "radius", what)?,
            },
        });
    }
    let mut effects = Vec::new();
    for e in list_of(field(&items, "effects"), "`effects`")? {
        let f = entries(
            e,
            "an effect",
            &[
                "kind",
                "need",
                "delta",
                "memory_type",
                "impact",
                "summary_key",
            ],
        )?;
        let what = "an effect";
        effects.push(match kind_of_entry(&f, &EFFECT_KINDS, "effect")? {
            "add_need" => ActionEffectSpec::AddNeed {
                need: text_field(&f, "need", what)?,
                delta: int_field(&f, "delta", what)?,
            },
            _ => ActionEffectSpec::AddMemory {
                memory_type: text_field(&f, "memory_type", what)?,
                impact: int_field(&f, "impact", what)?,
                summary_key: text_field(&f, "summary_key", what)?,
            },
        });
    }
    if restores.len() > MAX_ACTION_LIST
        || preconditions.len() > MAX_ACTION_LIST
        || effects.len() > MAX_ACTION_LIST
    {
        return Err(format!(
            "an action may have at most {MAX_ACTION_LIST} restores, {MAX_ACTION_LIST} preconditions and {MAX_ACTION_LIST} effects"
        ));
    }
    Ok(ActionSpec {
        id,
        summary,
        within,
        restores,
        preconditions,
        effects,
        interruptible: bool_field(&items, "interruptible", true, "an action")?,
    })
}

fn int32(v: i64, what: &str) -> Result<i32, String> {
    i32::try_from(v).map_err(|_| format!("{what} is out of range"))
}

fn uint32(v: i64, what: &str) -> Result<u32, String> {
    u32::try_from(v).map_err(|_| format!("{what} must not be negative"))
}

/// A registered pack action as the core's [`ActionDef`]: `<pack>.<id>`, one `at` tile parameter, walk there
/// and stay for the reservation. The core's registry checks the rest (ranges, counts, namespace).
pub(crate) fn action_def(pack: &str, a: &ActionSpec) -> Result<ActionDef, String> {
    let id = ActionId::new(&format!("{pack}.{}", a.id))
        .map_err(|e| format!("action '{}': {e}", a.id))?;
    let origin = Origin::Pack(PackId::new(pack).map_err(|e| format!("pack id: {e}"))?);
    let mut restores = Vec::new();
    for r in &a.restores {
        restores.push(Restore {
            need: r.need.clone(),
            per_hour: uint32(r.per_hour, "a restore's per_hour")?,
            company: r.company,
        });
    }
    let mut preconditions = Vec::new();
    for c in &a.preconditions {
        preconditions.push(match c {
            ConditionSpec::NeedAtMost { need, value } => Precondition::NeedAtMost {
                need: need.clone(),
                max: int32(*value, "a need threshold")?,
            },
            ConditionSpec::NeedAtLeast { need, value } => Precondition::NeedAtLeast {
                need: need.clone(),
                min: int32(*value, "a need threshold")?,
            },
            ConditionSpec::Capacity { id, min } => Precondition::Capacity {
                id: id.clone(),
                min: int32(*min, "a capacity threshold")?,
            },
            ConditionSpec::Company { radius } => Precondition::Company {
                radius: uint32(*radius, "a company radius")?,
            },
        });
    }
    let mut effects = Vec::new();
    for e in &a.effects {
        effects.push(match e {
            ActionEffectSpec::AddNeed { need, delta } => Effect::AddNeed {
                need: need.clone(),
                delta: int32(*delta, "a need change")?,
            },
            ActionEffectSpec::AddMemory {
                memory_type,
                impact,
                summary_key,
            } => Effect::AddMemory {
                with: None,
                memory_type: memory_type.clone(),
                impact: int32(*impact, "a memory impact")?,
                summary_key: summary_key.clone(),
            },
        });
    }
    Ok(ActionDef {
        id,
        origin,
        params: ParamSchema::new().field("at", Field::required(FieldSchema::Tile)),
        steps: vec![
            StepTemplate::MoveTo {
                param: "at".into(),
                within: a.within,
            },
            StepTemplate::PerformUntilSlotEnd,
        ],
        interruptible: a.interruptible,
        // Proposable by the LLM only with the `ai` capability, which arrives in Stage 10.
        ai_proposable: false,
        summary: a.summary.clone(),
        restores,
        preconditions,
        effects,
    })
}
