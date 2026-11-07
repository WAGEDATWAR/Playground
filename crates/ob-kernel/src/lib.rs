//! Oberon kernel: the deterministic primitives every game builds on (Blueprint v3.22 §2.1).
//!
//! Extracted from `pg-core` in step X1 (decision D-092, ED-005): the code moved unchanged, so every
//! Playground hash, replay and save is byte-identical. Pure, headless and deterministic: no I/O, no
//! clock, no scripting VM, no floating point in authoritative state.
//!
//! Interim seams, to be opened in later steps (see `docs/oberon/ENGINE-VS-GAME.md` §3):
//! * Entity kinds are open (`id::KindId`, `id::KindSet`, step X2); each game declares its own.
//! * `rng::Stream` still names Playground's built-in streams (registered per game from step X2/X3).
//! * `hash` still mixes the `pg-rows-v1` domain tag (a game-supplied parameter from step X3).
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic, clippy::float_cmp)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

pub use ob_canon as canon;
pub mod hash;
pub mod id;
pub mod num;
pub mod read;
pub mod rng;
pub mod slot;
pub mod table;
pub mod vectors;
