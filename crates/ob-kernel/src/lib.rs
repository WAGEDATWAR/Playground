//! Oberon kernel: the deterministic base every game builds on (Blueprint §2.1).
//!
//! It holds the primitives (hashing, ids, numbers, randomness, tables, the strict reader), the clock, and since
//! step X4 the world itself: a game implements [`game::Game`] once and gets a [`world::World`] that saves,
//! restores and hashes its tables. Pure, headless and deterministic: no I/O, no wall clock, no scripting VM, no
//! floating point in authoritative state.
//!
//! Still in the game crate: the tick pipeline, commands, replay, events and reasons (step X5) and the calendar
//! (step X6). See `docs/oberon/ROADMAP.md`.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic, clippy::float_cmp)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

pub use ob_canon as canon;
pub mod ext;
pub mod game;
pub mod hash;
pub mod hooks;
pub mod id;
pub mod num;
pub mod read;
pub mod rng;
pub mod slot;
pub mod table;
pub mod tick;
#[cfg(test)]
mod toy;
pub mod vectors;
pub mod world;
