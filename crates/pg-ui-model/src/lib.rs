//! Playground's screens (no drawing), built from the engine's widgets (`ob-ui-model`). Blueprint §14.
//!
//! * [`types`]: events in, effects out, and the data screens show.
//! * [`app`] and `screens`: the screen state machines, pure functions from events to state and effects.
//! * [`inspector`] and [`journal`]: the windows about a resident and about the town.
//! * [`palette`]: the colours of the map.
//!
//! Nothing in this crate touches a window, the disk, the network or the simulation, so every flow is tested
//! headless.

pub mod app;
pub mod inspector;
pub mod journal;
pub mod palette;
pub mod screens;
pub mod types;

// The engine's parts, as Playground uses them.
pub use ob_ui_model::{console, layout, overlay, widget};

pub use app::{AppModel, Screen};
pub use types::{AppEffect, Key, UiEvent};
pub use widget::{Tree, Widget};

#[cfg(test)]
mod tests;
