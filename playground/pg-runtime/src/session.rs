//! The simulation thread (Blueprint §1, §6.1): the engine's session, running a Playground town.

/// See [`ob_runtime::session::Session`].
pub type Session = ob_runtime::session::Session<crate::sim_loop::TownLoop>;
