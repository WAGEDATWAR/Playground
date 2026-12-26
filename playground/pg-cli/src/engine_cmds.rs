//! The engine's commands, told about Playground.

use crate::shared::{load_content, DEFAULT_CONTENT_DIR};
use ob_cli::{ai, api, content, events, kernel, replay, strings, Command};
use ob_content::{ComponentRegistry, ValidationReport};
use pg_game::action::ActionRegistry;
use pg_game::content::ContentSet;
use pg_game::gamedata::GameData;
use pg_game::time::{flags_for, SlotMinutes};
use pg_game::world::Playground;
use pg_persist::{PlaygroundSaves, Saves};
use pg_runtime::identity::{AI_KEYS, KEYRING_SERVICE, PLAYER2_CLIENT_ID};
use pg_script::host::{ScriptHost, ScriptLimits, ScriptPackInput};
use std::sync::Arc;

/// Playground, as the engine's commands see it.
pub struct PlaygroundTool;

pub fn commands() -> Vec<Command> {
    [
        kernel::commands::<Playground>(),
        replay::commands::<PlaygroundTool>(),
        content::commands::<PlaygroundTool>(),
        strings::commands::<PlaygroundTool>(&pg_game::reason::SENTENCES),
        events::commands(pg_game::events::catalog()),
        api::commands(&pg_api::API),
        ai::commands(ai::AiTool {
            service: KEYRING_SERVICE,
            keys: AI_KEYS,
            client_id: PLAYER2_CLIENT_ID,
            client_id_var: "PG_PLAYER2_CLIENT_ID",
            data_dir: "pg-data",
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl content::ContentTool for PlaygroundTool {
    type Tables = GameData;
    const GAME: &'static str = PlaygroundSaves::NAMES.product;
    const DEFAULT_PACKS: &'static [&'static str] = &[DEFAULT_CONTENT_DIR];

    fn components() -> ComponentRegistry {
        pg_game::components::registry()
    }

    /// Occupations may use actions packs register in their scripts (API 0.2), so this starts the scripts to
    /// learn them; a pack that fails to start contributes none.
    fn check(set: &ContentSet) -> ValidationReport {
        let scripts: Vec<ScriptPackInput> = set
            .script_packs()
            .iter()
            .map(ScriptPackInput::from_content)
            .collect();
        let host = ScriptHost::new(&scripts, 1, ScriptLimits::default());
        let registry = ActionRegistry::with_extra(host.registrations().iter().cloned())
            .unwrap_or_else(|_| ActionRegistry::builtin());
        pg_game::population::check_occupations(set.game(), &registry)
    }
}

impl replay::ReplayTool for PlaygroundTool {
    type Saves = PlaygroundSaves;

    fn load_content(dirs: &[String]) -> Result<Arc<ContentSet>, String> {
        if dirs.is_empty() {
            load_content(&[DEFAULT_CONTENT_DIR.to_owned()])
        } else {
            load_content(dirs)
        }
    }

    fn describe_tick(tick: u64) -> String {
        let flags = flags_for(tick, SlotMinutes::DEFAULT);
        let minute = flags.minute_of_day;
        format!("day {}, {:02}:{:02}", flags.day, minute / 60, minute % 60)
    }
}
