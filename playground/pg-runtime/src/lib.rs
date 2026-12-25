//! Playground's application controller and what the engine's runtime (`ob-runtime`) needs to run a town: how its
//! sims are built, what the UI is shown of them, dialogue, mods and settings. Blueprint §1, §6.

pub mod app;
pub mod backdrop;
pub mod devtools;
pub mod dialogue;
pub mod exec;
pub mod identity;
pub mod inspect;
pub mod journal;
pub mod keyframes;
pub mod mods;
pub mod preview;
pub mod scenario_env;
pub mod session;
pub mod settings;
pub mod sim_loop;
pub mod snapshot;
pub mod thumbnail;

// The engine's parts that need nothing from Playground.
pub use ob_runtime::{control, guard, pool, profile};
