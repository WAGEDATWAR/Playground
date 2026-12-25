//! Pure, headless, deterministic simulation core. Blueprint §0, §4-§9.
//! No I/O, no clock, no scripting VM, no floating point in authoritative state.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic, clippy::float_cmp)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

pub use ob_canon as canon;
// The Oberon kernel (D-092), re-exported so every `crate::hash::..` path is unchanged. `ext`, `hooks`, `id`,
// `rng`, `time` and `world` below add Playground's declarations to the kernel module of that name.
pub use ob_kernel::{hash, num, read, shadow, table, vectors};
pub mod action;
pub mod activity;
pub mod capacity;
pub mod commands;
pub mod commitment;
pub mod components;
pub mod containment;
pub mod content;
pub mod conversation;
pub mod dev;
pub mod effects;
pub mod events;
pub mod ext;
pub mod gamedata;
pub mod hooks;
pub mod id;
pub mod input;
pub mod journal;
pub mod life;
pub mod map;
pub mod meetup;
pub mod memory;
pub mod movement;
pub mod object;
pub mod occupancy;
pub mod path;
pub mod pawn;
pub mod pipeline;
pub mod population;
pub mod reason;
pub mod replay;
#[cfg(test)]
mod restore_tests;
pub mod rng;
pub mod schedule;
pub mod sim;
pub mod social;
pub mod time;
pub mod town;
pub mod world;
pub mod worldgen;
