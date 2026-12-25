//! Luau host: the `ScriptVm` boundary, sandbox profile, fuel and memory metering, and the host that runs packs
//! against a world (Blueprint §23).
//!
//! Only the private `luau` module imports the binding crate; everything else speaks the project's own
//! value, registration and error types from [`vm`]. What a pack can see of a game, and which functions the game
//! adds, comes from its [`ScriptBinding`].
#![forbid(unsafe_code)]

pub mod binding;
pub mod host;
mod luau;
pub mod parse;
pub mod vm;

pub use binding::ScriptBinding;
pub use luau::{LuauVm, MAX_SOURCE_BYTES};
pub use vm::*;

#[cfg(test)]
mod tests;
