//! Events: what a step reports having happened (Blueprint §6.2).
//!
//! An event is a kind (text, so packs can add `<pack>.<name>`) and a detail. Events are not part of the hashed
//! state. What each kind carries is declared in an event catalog (`ob_content::events`), which needs the
//! content schemas and therefore lives above the kernel.

use crate::canon::{Canon, ToCanon};

/// A recorded event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub tick: u64,
    pub kind: String,
    pub detail: Canon,
}

impl Event {
    pub fn new(tick: u64, kind: impl Into<String>, detail: Canon) -> Event {
        Event {
            tick,
            kind: kind.into(),
            detail,
        }
    }

    /// The `input_rejected` event of a refused command. A refusal changes nothing in the world.
    pub fn rejected(tick: u64, command: &str, reason: &str) -> Event {
        Event::new(
            tick,
            "input_rejected",
            Canon::map([
                ("command", command.to_canon()),
                ("reason", reason.to_canon()),
            ]),
        )
    }
}
