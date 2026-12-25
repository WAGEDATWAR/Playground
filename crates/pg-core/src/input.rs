//! What enters a Playground town from outside: the kernel's logged inputs (`ob_kernel::input`; Blueprint §5.3,
//! §6.2 step 1) carrying Playground's [`Command`]s and its one [`SettingChange`].

use crate::canon::{Canon, CanonError, ToCanon};
use crate::content::ContentSet;
use crate::pipeline::Event;
use crate::time::SlotMinutes;
use crate::world::{Playground, WorldState};
pub use ob_kernel::input::{GameInput, KernelCommand, SubmitError};

pub use crate::commands::Command;

pub type SimInput = ob_kernel::input::SimInput<Playground>;
pub type StampedInput = ob_kernel::input::StampedInput<Playground>;
pub type InputQueue = ob_kernel::input::InputQueue<Playground>;

/// A change to a world setting. Validated when applied; an invalid value is rejected, never clamped.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingChange {
    SlotMinutes(u32),
}

impl ToCanon for SettingChange {
    fn to_canon(&self) -> Canon {
        match self {
            SettingChange::SlotMinutes(m) => {
                Canon::map([("key", Canon::str("slot_minutes")), ("value", m.to_canon())])
            }
        }
    }
}

impl GameInput<Playground> for SettingChange {
    fn from_canon(c: &Canon) -> Result<SettingChange, CanonError> {
        let key = c
            .field("key")?
            .as_str()
            .ok_or_else(|| CanonError::new("setting key must be text"))?;
        match key {
            "slot_minutes" => {
                let v = c
                    .field("value")?
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok());
                Ok(SettingChange::SlotMinutes(v.ok_or_else(|| {
                    CanonError::new("bad slot_minutes value")
                })?))
            }
            other => Err(CanonError(format!("unknown setting '{other}'"))),
        }
    }

    fn apply(
        &self,
        world: &mut WorldState,
        _content: Option<&ContentSet>,
        tick: u64,
        events: &mut Vec<Event>,
    ) {
        match self {
            SettingChange::SlotMinutes(m) => match SlotMinutes::new(*m) {
                Ok(slot) => {
                    let changed = world.game.settings.slot_minutes != slot;
                    world.game.settings.slot_minutes = slot;
                    if changed {
                        // Commitments are agreed in slots, so a different slot length voids them; schedules
                        // are replanned at the next slot boundary because their length no longer matches.
                        for id in crate::commitment::cancel_live(world, "the slot length changed") {
                            events.push(Event {
                                tick,
                                kind: "commitment.cancelled".into(),
                                detail: Canon::map([("commitment", id.to_canon())]),
                            });
                        }
                    }
                    events.push(Event {
                        tick,
                        kind: "setting_changed".into(),
                        detail: Canon::map([
                            ("key", Canon::str("slot_minutes")),
                            ("value", m.to_canon()),
                        ]),
                    });
                }
                Err(e) => events.push(rejected(tick, &e.to_string())),
            },
        }
    }
}

fn rejected(tick: u64, reason: &str) -> Event {
    Event {
        tick,
        kind: "input_rejected".into(),
        detail: Canon::map([("reason", Canon::str(reason))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::{EntityId, Kind};

    fn nudge(actor: Option<EntityId>, amount: i32) -> SimInput {
        SimInput::Command {
            actor,
            cmd: Command::DevNudge { amount },
        }
    }

    fn pawn(n: u32) -> EntityId {
        EntityId::new(Kind::Pawn, n)
    }

    #[test]
    fn past_ticks_are_rejected_and_present_or_future_accepted() {
        let mut q = InputQueue::new();
        assert!(matches!(
            q.submit(10, 9, nudge(None, 1)),
            Err(SubmitError::InThePast {
                input_tick: 9,
                now: 10
            })
        ));
        assert!(q.submit(10, 10, nudge(None, 1)).is_ok());
        assert!(q.submit(10, 99, nudge(None, 1)).is_ok());
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn drain_returns_only_due_inputs() {
        let mut q = InputQueue::new();
        q.submit(0, 5, nudge(None, 1)).unwrap();
        q.submit(0, 6, nudge(None, 2)).unwrap();
        q.submit(0, 5, nudge(None, 3)).unwrap();
        assert!(q.drain_for(4).is_empty());
        let due: Vec<_> = q.drain_for(5).into_iter().map(|s| s.seq).collect();
        assert_eq!(due, vec![0, 2]);
        assert_eq!(q.len(), 1);
        assert_eq!(q.drain_for(5).len(), 0, "drained inputs do not come back");
        assert_eq!(q.drain_for(6).len(), 1);
    }

    #[test]
    fn order_is_kind_then_actor_then_sequence_regardless_of_submission_order() {
        let mut q = InputQueue::new();
        q.submit(0, 7, nudge(Some(pawn(3)), 30)).unwrap(); // seq 0
        q.submit(0, 7, nudge(Some(pawn(1)), 10)).unwrap(); // seq 1
        q.submit(0, 7, nudge(None, 0)).unwrap(); // seq 2
        q.submit(
            0,
            7,
            SimInput::SettingChange(SettingChange::SlotMinutes(60)),
        )
        .unwrap(); // seq 3
        q.submit(0, 7, nudge(Some(pawn(1)), 11)).unwrap(); // seq 4
        let order: Vec<_> = q.drain_for(7).into_iter().map(|s| s.seq).collect();
        // setting first; then commands by actor (None < pawn_1 < pawn_3), ties by sequence.
        assert_eq!(order, vec![3, 2, 1, 4, 0]);
    }

    #[test]
    fn canon_round_trip() {
        let inputs = [
            nudge(None, -5),
            nudge(Some(pawn(46)), i32::MAX),
            SimInput::SettingChange(SettingChange::SlotMinutes(15)),
        ];
        for (i, input) in inputs.into_iter().enumerate() {
            let stamped = StampedInput {
                tick: 100 + i as u64,
                seq: i as u64,
                input,
            };
            let back = StampedInput::from_canon(&stamped.to_canon()).unwrap();
            assert_eq!(back, stamped);
        }
    }

    #[test]
    fn decoding_rejects_malformed_input() {
        let bad = Canon::map([("kind", Canon::str("teleport"))]);
        assert!(SimInput::from_canon(&bad).is_err());
        let no_amount = Canon::map([("type", Canon::str("dev_nudge"))]);
        assert!(Command::from_canon(&no_amount).is_err());
        let huge = Canon::map([
            ("type", Canon::str("dev_nudge")),
            ("amount", Canon::Int(i128::from(i64::MAX))),
        ]);
        assert!(Command::from_canon(&huge).is_err(), "amount must fit i32");
        assert!(SettingChange::from_canon(&Canon::map([
            ("key", Canon::str("nope")),
            ("value", Canon::Int(1))
        ]))
        .is_err());
    }
}
