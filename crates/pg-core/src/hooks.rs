//! Where Playground asks packs for a bounded value, and how it hands them events.
//!
//! The mechanism ([`HookPoint`], [`HookHost`], combining and clamping) is the kernel's; the points are
//! described once, in `pg-api`. This module names the ones Playground asks at.
//!
//! [`PackHost`] adds the other thing the core asks of scripts (API 0.2): the built-in EventSystem hands it the
//! tick's events to deliver to pack event handlers. It joins the kernel with the tick context it needs, in
//! Oberon step X5.

use crate::pipeline::{Event, TickCtx};
use crate::world::Playground;
pub use ob_kernel::hooks::{resolved, HookEffect, HookHost, HookPoint, Overrun, PackComponent};

/// Everything the core asks of the installed packs: answers to hook questions ([`HookHost`]) and the delivery
/// of events. Both methods have a default that does nothing, so a host that only answers hooks stays short.
pub trait PackHost: HookHost<Playground> {
    /// Whether any pack handles events of `kind` (the EventSystem only collects those). Default: none.
    fn listens(&self, _kind: &str) -> bool {
        false
    }

    /// Delivers `events` (emitted earlier this tick, in emission order, already filtered by
    /// [`PackHost::listens`]) to the pack handlers. Handlers write only through the core's validated paths;
    /// what goes wrong is reported through `ctx`. Default: nothing.
    fn deliver(&mut self, _ctx: &mut TickCtx<'_>, _events: &[Event]) {}
}

/// `need.decay_modifier`: permille scaling how fast needs fall.
pub fn need_decay() -> Option<&'static HookPoint> {
    pg_api::hook_point("need.decay_modifier")
}

/// `mood.comfort_shift`: points added to the need levels the mood rules read.
pub fn mood_comfort() -> Option<&'static HookPoint> {
    pg_api::hook_point("mood.comfort_shift")
}

/// `conversation.chance_modifier`: permille scaling the chance a pair starts talking.
pub fn conversation_chance() -> Option<&'static HookPoint> {
    pg_api::hook_point("conversation.chance_modifier")
}

/// Combines the packs' answers with the point's combiner and clamps them to the engine's range.
pub fn resolve(point: &HookPoint, answers: &[i64]) -> i64 {
    point.resolve(answers)
}

/// `schedule.leisure_weight`: permille scaling the appetite for planned leisure over open time.
pub fn leisure_weight() -> Option<&'static HookPoint> {
    pg_api::hook_point("schedule.leisure_weight")
}

/// `movement.speed_modifier`: permille of normal walking speed.
pub fn movement_speed() -> Option<&'static HookPoint> {
    pg_api::hook_point("movement.speed_modifier")
}

/// `memory.importance_modifier`: permille scaling a new memory's importance.
pub fn memory_importance() -> Option<&'static HookPoint> {
    pg_api::hook_point("memory.importance_modifier")
}

/// `commitment.accept_modifier`: affinity points added to the invitee's regard for the proposer when deciding
/// whether they are on bad terms.
pub fn accept_modifier() -> Option<&'static HookPoint> {
    pg_api::hook_point("commitment.accept_modifier")
}

/// `relationship.delta_modifier`: permille scaling a conversation's change to a relationship.
pub fn relationship_delta() -> Option<&'static HookPoint> {
    pg_api::hook_point("relationship.delta_modifier")
}

/// The number of ticks a step takes when a pawn walks at `permille` of normal speed (never below one).
pub fn scaled_step_ticks(base: u32, permille: i64) -> u32 {
    if permille <= 0 {
        return base;
    }
    let scaled = (i64::from(base) * 1000 + permille / 2) / permille;
    u32::try_from(scaled.max(1)).unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_ticks_scale_inversely_with_speed() {
        assert_eq!(scaled_step_ticks(10, 1000), 10);
        assert_eq!(scaled_step_ticks(10, 500), 20);
        assert_eq!(scaled_step_ticks(10, 1500), 7);
        assert_eq!(scaled_step_ticks(2, 1500), 1);
        assert_eq!(scaled_step_ticks(1, 1500), 1);
        assert_eq!(scaled_step_ticks(2, 500), 4);
        assert_eq!(scaled_step_ticks(5, 0), 5);
    }

    #[test]
    fn the_movement_point_exists_and_clamps() {
        let p = movement_speed().expect("the movement hook is part of the API");
        assert_eq!(resolve(p, &[]), 1000);
        assert_eq!(resolve(p, &[10_000]), 1500);
        assert_eq!(resolve(p, &[1]), 500);
    }
}
