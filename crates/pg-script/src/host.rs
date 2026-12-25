//! The engine's script host, for Playground.

pub use ob_script::host::{
    LoadFailure, MeterRow, ScriptLimits, ScriptMeter, ScriptPackInput, VmFactory,
};

use crate::PlaygroundScripts;
use ob_script::host as engine;
use pg_core::pipeline::Pipeline;
use std::sync::{Arc, Mutex};

pub type ScriptHost = engine::ScriptHost<PlaygroundScripts>;
pub type HostHooks = engine::HostHooks<PlaygroundScripts>;

/// [`ob_script::host::install`] for Playground.
pub fn install(
    host: &Arc<Mutex<ScriptHost>>,
    pipeline: &mut Pipeline,
) -> Result<HostHooks, String> {
    engine::install(host, pipeline)
}

/// [`ob_script::host::attach`] for Playground.
pub fn attach(
    packs: &[ScriptPackInput],
    seed: u64,
    limits: ScriptLimits,
    pipeline: &mut Pipeline,
) -> Result<(Arc<Mutex<ScriptHost>>, HostHooks), String> {
    engine::attach(packs, seed, limits, pipeline)
}

/// [`ob_script::host::attach_with_meter`] for Playground.
pub fn attach_with_meter(
    packs: &[ScriptPackInput],
    seed: u64,
    limits: ScriptLimits,
    meter: Option<Arc<ScriptMeter>>,
    pipeline: &mut Pipeline,
) -> Result<(Arc<Mutex<ScriptHost>>, HostHooks), String> {
    engine::attach_with_meter(packs, seed, limits, meter, pipeline)
}
