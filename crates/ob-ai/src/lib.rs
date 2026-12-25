//! Provider adapters, circuit breaker, settings and the AI client. Blueprint §9-§10.
//!
//! Milestone 0.7 builds the skeleton: pure provider adapters, the breaker, settings and key handling,
//! and a client that is safe to fail. What a game asks for, and its checks on the answer, are the game's own.

pub mod breaker;
pub mod client;
pub mod error;
pub mod login;
pub mod provider;
pub mod selfcheck;
pub mod settings;
