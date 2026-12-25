//! What a game's screens are made of, without drawing anything (Blueprint §14; ED-023).
//!
//! * [`widget`]: the widget tree every screen produces, with a text snapshot (suggestion S-027).
//! * [`types`]: events in, effects out, and the data that settings, mods and AI screens show. A game adds events
//!   and effects of its own.
//! * [`layout`]: where drawers unroll and how grids size themselves.
//! * [`overlay`] and [`console`]: the developer overlay's and the developer console's models.
//!
//! The screens themselves belong to the game. Every text is asked for by its string-table key, so a game that uses
//! the overlay or the console has their `ui.overlay.*` and `ui.console.*` strings.
#![forbid(unsafe_code)]

pub mod console;
pub mod layout;
pub mod overlay;
pub mod types;
pub mod widget;

pub use types::{AppEffect, Key, UiEvent};
pub use widget::{Tree, Widget};
