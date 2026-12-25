//! Inputs and their ordered queue (Blueprint §5.3, §6.2 step 1).
//!
//! Every external influence on a world is a [`SimInput`] stamped with the tick at which it applies.
//! `(initial state | seed + content) + input log` always reproduces the same state, which is what makes
//! replay, save/reload equivalence and bug reports possible.
//!
//! Inputs due on the same tick apply in the order `(kind order, actor, sequence)`, so the result never
//! depends on how the runtime happened to deliver them.
//!
//! What a setting or a command is belongs to the game ([`GameInput`]); the few commands that only touch the
//! kernel's own state are [`KernelCommand`]s.

use crate::canon::{Canon, CanonError, ToCanon};
use crate::event::Event;
use crate::game::Game;
use crate::id::EntityId;
use crate::world::World;
use std::collections::BTreeMap;
use std::fmt;

/// A game's commands, or its setting changes: something that is logged, and changes the world when its tick
/// comes.
pub trait GameInput<G: Game>:
    Clone + fmt::Debug + PartialEq + Eq + ToCanon + Send + Sync + 'static
{
    /// Decodes the canonical form. The form is part of every saved input log, so it must stay readable.
    fn from_canon(c: &Canon) -> Result<Self, CanonError>;

    /// Validates the input and applies it. `tick` is the tick it was stamped with. A refusal changes nothing
    /// and is reported as an `input_rejected` event ([`Event::rejected`]).
    fn apply(
        &self,
        world: &mut World<G>,
        content: Option<&G::Content>,
        tick: u64,
        events: &mut Vec<Event>,
    );
}

/// The inputs of a game that has none of a kind (no settings, say). It has no values.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NoInput {}

impl ToCanon for NoInput {
    fn to_canon(&self) -> Canon {
        match *self {}
    }
}

impl<G: Game> GameInput<G> for NoInput {
    fn from_canon(_: &Canon) -> Result<NoInput, CanonError> {
        Err(CanonError::new("this game has no such input"))
    }

    fn apply(&self, _: &mut World<G>, _: Option<&G::Content>, _: u64, _: &mut Vec<Event>) {
        match *self {}
    }
}

/// Commands that only touch what the kernel owns, so every game has them. They are logged like the game's
/// commands (kind `command`), which is why a game may not use their type names ([`KernelCommand::TYPES`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KernelCommand {
    /// Quarantines a pack whose script call ran past the wall-clock watchdog (DF-019, Blueprint §23.6). The
    /// watchdog reads a clock, so its verdict cannot be recomputed on replay; the runtime records it as this
    /// input instead, and replaying the input reproduces the quarantine.
    QuarantinePack { pack: String, reason: String },
}

impl KernelCommand {
    /// The `type` names in the canonical form.
    pub const TYPES: [&'static str; 1] = ["quarantine_pack"];

    fn from_canon(c: &Canon) -> Result<KernelCommand, CanonError> {
        let text = |key: &str| {
            c.field(key)?
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| CanonError(format!("'{key}' must be text")))
        };
        match text("type")?.as_str() {
            "quarantine_pack" => Ok(KernelCommand::QuarantinePack {
                pack: text("pack")?,
                reason: text("reason")?,
            }),
            other => Err(CanonError(format!("unknown command type '{other}'"))),
        }
    }

    fn apply<G: Game>(&self, world: &mut World<G>, tick: u64, events: &mut Vec<Event>) {
        match self {
            KernelCommand::QuarantinePack { pack, reason } => {
                if pack.is_empty() || pack.len() > 64 || reason.len() > 400 {
                    events.push(Event::rejected(
                        tick,
                        "quarantine_pack",
                        "bad pack id or reason",
                    ));
                } else if world.ext.record_error(pack, tick, 1, 1, true) {
                    events.push(Event::new(
                        tick,
                        "script.quarantined",
                        Canon::map([("pack", pack.to_canon()), ("reason", reason.to_canon())]),
                    ));
                }
            }
        }
    }
}

impl ToCanon for KernelCommand {
    fn to_canon(&self) -> Canon {
        match self {
            KernelCommand::QuarantinePack { pack, reason } => Canon::map([
                ("type", Canon::str("quarantine_pack")),
                ("pack", pack.to_canon()),
                ("reason", reason.to_canon()),
            ]),
        }
    }
}

/// Everything that can enter a simulation from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SimInput<G: Game> {
    SettingChange(G::Setting),
    /// A command of the game, given by `actor` or by nobody in particular.
    Command {
        actor: Option<EntityId>,
        cmd: G::Command,
    },
    /// A command of the kernel.
    Kernel {
        actor: Option<EntityId>,
        cmd: KernelCommand,
    },
}

impl<G: Game> SimInput<G> {
    /// Application order between kinds on the same tick: settings first, then commands.
    pub fn kind_order(&self) -> u8 {
        match self {
            SimInput::SettingChange(_) => 0,
            SimInput::Command { .. } | SimInput::Kernel { .. } => 1,
        }
    }

    pub fn actor(&self) -> Option<EntityId> {
        match self {
            SimInput::SettingChange(_) => None,
            SimInput::Command { actor, .. } | SimInput::Kernel { actor, .. } => *actor,
        }
    }

    /// Applies the input to `world`. A simulation does this itself when the input's tick comes.
    pub fn apply(
        &self,
        world: &mut World<G>,
        content: Option<&G::Content>,
        tick: u64,
        events: &mut Vec<Event>,
    ) {
        match self {
            SimInput::SettingChange(s) => s.apply(world, content, tick, events),
            SimInput::Command { cmd, .. } => cmd.apply(world, content, tick, events),
            SimInput::Kernel { cmd, .. } => cmd.apply(world, tick, events),
        }
    }

    pub fn from_canon(c: &Canon) -> Result<SimInput<G>, CanonError> {
        let kind = c
            .field("kind")?
            .as_str()
            .ok_or_else(|| CanonError::new("input kind must be text"))?;
        match kind {
            "setting" => Ok(SimInput::SettingChange(G::Setting::from_canon(
                c.field("change")?,
            )?)),
            "command" => {
                let actor = match c.field("actor")? {
                    Canon::Null => None,
                    other => Some(
                        other
                            .as_str()
                            .and_then(|s| EntityId::parse(G::kinds(), s).ok())
                            .ok_or_else(|| CanonError::new("bad actor id"))?,
                    ),
                };
                let cmd = c.field("cmd")?;
                let ours = cmd
                    .get("type")
                    .and_then(Canon::as_str)
                    .is_some_and(|t| KernelCommand::TYPES.contains(&t));
                Ok(if ours {
                    SimInput::Kernel {
                        actor,
                        cmd: KernelCommand::from_canon(cmd)?,
                    }
                } else {
                    SimInput::Command {
                        actor,
                        cmd: G::Command::from_canon(cmd)?,
                    }
                })
            }
            other => Err(CanonError(format!("unknown input kind '{other}'"))),
        }
    }
}

impl<G: Game> ToCanon for SimInput<G> {
    fn to_canon(&self) -> Canon {
        let command = |actor: &Option<EntityId>, cmd: Canon| {
            Canon::map([
                ("kind", Canon::str("command")),
                ("actor", actor.to_canon()),
                ("cmd", cmd),
            ])
        };
        match self {
            SimInput::SettingChange(s) => {
                Canon::map([("kind", Canon::str("setting")), ("change", s.to_canon())])
            }
            SimInput::Command { actor, cmd } => command(actor, cmd.to_canon()),
            SimInput::Kernel { actor, cmd } => command(actor, cmd.to_canon()),
        }
    }
}

/// An input with the tick it applies on and its submission sequence number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampedInput<G: Game> {
    pub tick: u64,
    pub seq: u64,
    pub input: SimInput<G>,
}

/// Why a submission was refused.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SubmitError {
    /// The input's tick has already been simulated.
    InThePast { input_tick: u64, now: u64 },
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SubmitError::InThePast { input_tick, now } => {
                write!(f, "input for tick {input_tick} submitted at tick {now}: that tick is already simulated")
            }
        }
    }
}

impl std::error::Error for SubmitError {}

type QueueKey = (u64, u8, Option<EntityId>, u64);

/// Pending inputs, ordered for application.
#[derive(Clone, Debug)]
pub struct InputQueue<G: Game> {
    pending: BTreeMap<QueueKey, StampedInput<G>>,
    next_seq: u64,
}

impl<G: Game> Default for InputQueue<G> {
    fn default() -> Self {
        InputQueue {
            pending: BTreeMap::new(),
            next_seq: 0,
        }
    }
}

impl<G: Game> InputQueue<G> {
    pub fn new() -> InputQueue<G> {
        InputQueue::default()
    }

    /// Queues `input` to apply at `tick`. `now` is the current clock tick.
    pub fn submit(
        &mut self,
        now: u64,
        tick: u64,
        input: SimInput<G>,
    ) -> Result<StampedInput<G>, SubmitError> {
        if tick < now {
            return Err(SubmitError::InThePast {
                input_tick: tick,
                now,
            });
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let stamped = StampedInput { tick, seq, input };
        let key = (tick, stamped.input.kind_order(), stamped.input.actor(), seq);
        self.pending.insert(key, stamped.clone());
        Ok(stamped)
    }

    /// Removes and returns every input due at `tick`, in application order.
    pub fn drain_for(&mut self, tick: u64) -> Vec<StampedInput<G>> {
        let later = self
            .pending
            .split_off(&(tick.saturating_add(1), 0, None, 0));
        let due = std::mem::replace(&mut self.pending, later);
        due.into_values().collect()
    }

    /// The pending inputs in application order, plus the next sequence number (for snapshots).
    pub fn snapshot(&self) -> (Vec<StampedInput<G>>, u64) {
        (self.pending.values().cloned().collect(), self.next_seq)
    }

    /// Rebuilds a queue from a snapshot. Keys are recomputed from the inputs, so order is preserved.
    pub fn restore(next_seq: u64, inputs: Vec<StampedInput<G>>) -> InputQueue<G> {
        let pending = inputs
            .into_iter()
            .map(|s| ((s.tick, s.input.kind_order(), s.input.actor(), s.seq), s))
            .collect();
        InputQueue { pending, next_seq }
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

impl<G: Game> ToCanon for StampedInput<G> {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("tick", self.tick.to_canon()),
            ("seq", self.seq.to_canon()),
            ("input", self.input.to_canon()),
        ])
    }
}

impl<G: Game> StampedInput<G> {
    pub fn from_canon(c: &Canon) -> Result<StampedInput<G>, CanonError> {
        Ok(StampedInput {
            tick: c
                .field("tick")?
                .as_u64()
                .ok_or_else(|| CanonError::new("bad tick"))?,
            seq: c
                .field("seq")?
                .as_u64()
                .ok_or_else(|| CanonError::new("bad seq"))?,
            input: SimInput::from_canon(c.field("input")?)?,
        })
    }
}

#[cfg(test)]
mod tests;
