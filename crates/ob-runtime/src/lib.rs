//! Runs a game: the simulation loop on its own thread, run states, autosave, keyframes and time scrub, shadow
//! verification, the worker pool and the hand-over of views to the UI (Blueprint §1, §6; ED-023).
//!
//! The crate knows no game. A game says what its sims are built from ([`keyframes::SimFactory`]) and implements
//! [`sim_loop::LoopGame`]: what the UI is shown, and what happens around a tick outside the simulation.
#![forbid(unsafe_code)]

pub mod console;
pub mod control;
pub mod guard;
pub mod keyframes;
pub mod pool;
pub mod profile;
pub mod publish;
pub mod session;
pub mod sim_loop;

#[cfg(test)]
mod testkit;
