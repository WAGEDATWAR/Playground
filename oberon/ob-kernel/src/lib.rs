//! Oberon kernel: the deterministic base every game builds on (`docs/oberon/ARCHITECTURE.md`).
//!
//! A game implements [`game::Game`] once and gets a [`world::World`] that saves, restores and hashes its tables,
//! a [`sim::Sim`] that steps it, a logged input queue, and replay with tools to find where two runs part. The
//! primitives they are built from (hashing, ids, numbers, randomness, tables, the strict reader) are here too.
//! Pure, headless and deterministic: no I/O, no wall clock, no scripting VM, no floating point in
//! authoritative state.
//!
//! The kernel counts ticks; what they mean in time is the game's [`calendar`]. `ob-sample` is a small complete
//! game.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic, clippy::float_cmp)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

pub use ob_canon as canon;
pub mod calendar;
pub mod event;
pub mod ext;
pub mod game;
pub mod hash;
pub mod hooks;
pub mod id;
pub mod input;
pub mod num;
pub mod pipeline;
pub mod read;
pub mod reason;
pub mod replay;
pub mod rng;
pub mod shadow;
pub mod sim;
pub mod slot;
pub mod table;
pub mod tick;
#[cfg(test)]
mod toy;
pub mod vectors;
pub mod world;
