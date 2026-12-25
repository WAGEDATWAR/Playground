//! Playground's side of the script host (`ob-script`): what its packs see of a pawn, and `pg.actions`.
//!
//! The virtual machine, its sandbox and the host that drives it are the engine's. [`PlaygroundScripts`] tells them
//! about this game; the aliases below save everyone else from having to name it.
#![forbid(unsafe_code)]

mod actions;
pub mod host;

pub use actions::{ActionEffectSpec, ActionSpec, ConditionSpec, RestoreSpec};
pub use ob_script::vm::{
    Cadence, CallResult, ComponentSpec, EventHandlerSpec, FieldSpec, Fuel, GameSpec, HandlerId,
    HookSpec, LogLevel, Registrations, ScriptCommand, ScriptVm, SourceChunk, SystemSpec, Val,
    VmConfig, VmError, VmRules,
};
pub use ob_script::LuauVm;

use ob_api::{Api, ApiFn};
use ob_content::events::EventCatalog;
use ob_script::ScriptBinding;
use pg_core::action::{ActionDef, ActionRegistry};
use pg_core::canon::Canon;
use pg_core::id::{parse_id, EntityId, Kind, KindId};
use pg_core::pipeline::{Event, Pipeline, TownPipeline};
use pg_core::time::TimeFlags;
use pg_core::world::{Playground, WorldState};
use std::sync::Arc;

/// Playground, as the script host sees it.
#[derive(Copy, Clone, Debug)]
pub struct PlaygroundScripts;

impl ScriptBinding for PlaygroundScripts {
    type Game = Playground;
    type Registration = ActionDef;
    const SUBJECT: &'static str = "pawn";

    fn api() -> &'static Api {
        &pg_api::API
    }

    fn kinds() -> &'static [(&'static str, KindId)] {
        &[
            ("pawn", Kind::Pawn),
            ("object", Kind::Object),
            ("map", Kind::Map),
        ]
    }

    fn entities(world: &WorldState, kind: KindId) -> Vec<EntityId> {
        match kind {
            Kind::Pawn => world.game.pawns.iter().map(|(id, _)| id).collect(),
            Kind::Object => world.game.objects.iter().map(|(id, _)| id).collect(),
            Kind::Map => world.game.maps.iter().map(|(id, _)| id).collect(),
            _ => Vec::new(),
        }
    }

    /// Where a pawn is, its needs, mood, personality and job (API 0.1). Nothing yet for the other kinds.
    fn entity_fields(world: &WorldState, entity: EntityId) -> Vec<(&'static str, Val)> {
        let Some(p) = world.game.pawns.get(entity) else {
            return Vec::new();
        };
        let needs = p.needs.iter();
        let mut fields = vec![
            ("x", Val::Int(i64::from(p.position.tile.x))),
            ("y", Val::Int(i64::from(p.position.tile.y))),
            (
                "needs",
                Val::map(needs.map(|(k, v)| (k.clone(), Val::Int(i64::from(*v))))),
            ),
            ("mood", Val::Str(p.mood.clone())),
            ("outgoing", Val::Int(i64::from(p.outgoing))),
        ];
        if let Some(o) = &p.occupation {
            fields.push(("occupation", Val::Str(o.template.clone())));
        }
        fields
    }

    fn calendar_fields(now: &TimeFlags) -> Vec<(&'static str, Val)> {
        vec![
            ("day", Val::Int(i64::try_from(now.day).unwrap_or(i64::MAX))),
            ("minute", Val::Int(i64::from(now.minute_of_day))),
        ]
    }

    /// The pawn the event's detail names, while it lives.
    fn event_subject(world: &WorldState, event: &Event) -> Option<EntityId> {
        let named = event.detail.get("pawn").and_then(Canon::as_str)?;
        parse_id(named)
            .ok()
            .filter(|id| world.game.pawns.get(*id).is_some())
    }

    fn events() -> &'static EventCatalog {
        pg_core::events::catalog()
    }

    /// `pg.actions.register` is the only function of Playground's own.
    fn check(_function: &ApiFn, value: &Val) -> Result<String, String> {
        actions::parse_action(value).map(|a| format!("action '{}'", a.id))
    }

    fn convert(pack: &str, spec: &GameSpec) -> Result<ActionDef, String> {
        actions::action_def(pack, &actions::parse_action(&spec.value)?)
    }

    /// Registering into a scratch copy finds every refusal.
    fn check_all(all: &[ActionDef]) -> Result<(), String> {
        ActionRegistry::with_extra(all.iter().cloned())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn install(pipeline: &mut Pipeline, all: Vec<ActionDef>) -> Result<(), String> {
        let registry = ActionRegistry::with_extra(all).map_err(|e| e.to_string())?;
        pipeline.replace_actions(Arc::new(registry));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
