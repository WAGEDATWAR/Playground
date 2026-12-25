//! Hook points: where the engine asks packs for a bounded value (Blueprint §23.1 item 6, §23.9).
//!
//! The kernel holds the mechanism: what a [`HookPoint`] is, how several packs' answers combine and are
//! clamped, and the [`HookHost`] a script host implements to answer. Which points exist is declared as data
//! by the script API, and each game decides where it asks. A hook can bias a decision but never replace a
//! hard rule: whatever the packs answer, [`HookPoint::resolve`] clamps the combined value into the range the
//! engine allows.
//!
//! [`PackHost`] adds the other thing a simulation asks of scripts (API 0.2): the tick's events are handed to it
//! for the pack event handlers ([`crate::pipeline::EventSystem`]).

use crate::event::Event;
use crate::game::Game;
use crate::id::EntityId;
use crate::pipeline::TickCtx;
use crate::world::World;

/// How several packs' answers to one hook combine before the engine's clamp (Blueprint §23.9).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Combiner {
    Sum,
    /// Values are permille factors; the result is their product in permille, rounded half up.
    ProductPermille,
    Min,
    Max,
    /// The first pack in load order that answers.
    FirstWins,
}

impl Combiner {
    pub const fn name(self) -> &'static str {
        match self {
            Combiner::Sum => "sum",
            Combiner::ProductPermille => "product-permille",
            Combiner::Min => "min",
            Combiner::Max => "max",
            Combiner::FirstWins => "first-wins",
        }
    }

    /// Combines `values` (in pack load order). With no answers the result is `default`.
    pub fn combine(self, values: &[i64], default: i64) -> i64 {
        let Some(first) = values.first().copied() else {
            return default;
        };
        match self {
            Combiner::Sum => values.iter().fold(0i64, |a, v| a.saturating_add(*v)),
            Combiner::ProductPermille => values.iter().fold(1000i64, |a, v| {
                let p = i128::from(a) * i128::from(*v);
                let r = (p + if p >= 0 { 500 } else { -500 }) / 1000;
                i64::try_from(r).unwrap_or(if r < 0 { i64::MIN } else { i64::MAX })
            }),
            Combiner::Min => values.iter().copied().min().unwrap_or(default),
            Combiner::Max => values.iter().copied().max().unwrap_or(default),
            Combiner::FirstWins => first,
        }
    }
}

/// A place where the engine asks packs for a bounded value (Blueprint §23.1 item 6: bias, never override).
#[derive(Copy, Clone, Debug)]
pub struct HookPoint {
    pub id: &'static str,
    pub combiner: Combiner,
    /// The engine clamps the combined answer to `min..=max`.
    pub min: i64,
    pub max: i64,
    /// What the engine uses when no pack answers.
    pub default: i64,
    pub since: &'static str,
    pub summary: &'static str,
    /// The fields of the context table the hook receives.
    pub context: &'static str,
    /// Whether the question is about a pair: the context also has `other`, the second entity. The inspector
    /// asks these points per relationship, never about one pawn alone (DF-082).
    pub pair: bool,
}

impl HookPoint {
    /// Combines and clamps.
    pub fn resolve(&self, answers: &[i64]) -> i64 {
        self.combiner
            .combine(answers, self.default)
            .clamp(self.min, self.max)
    }
}

/// Answers hook questions from packs. Implementations run on the simulation thread.
pub trait HookHost<G: Game>: Send {
    /// The answers of every pack that registered for `point`, in pack load order. `subject` is the entity
    /// the question is about; `world` is a read-only view. No answers means "no opinion".
    fn ask(&mut self, point: &'static HookPoint, world: &World<G>, subject: EntityId) -> Vec<i64>;

    /// Like [`HookHost::ask`], but says which pack gave each answer, and changes nothing: no errors are
    /// recorded, nothing is metered. For explaining to a person what packs are doing to a pawn (the
    /// inspector); the simulation never uses it. The default is no explanation.
    fn explain(
        &mut self,
        _point: &'static HookPoint,
        _world: &World<G>,
        _subject: EntityId,
    ) -> Vec<(String, i64)> {
        Vec::new()
    }

    /// Like [`HookHost::ask`] for a question about a pair: `other` is the second entity (the proposer, for
    /// `commitment.accept_modifier`). Each answer names its pack, because the decision records who moved it.
    /// The default has no opinion.
    fn ask_about(
        &mut self,
        _point: &'static HookPoint,
        _world: &World<G>,
        _subject: EntityId,
        _other: EntityId,
    ) -> Vec<(String, i64)> {
        Vec::new()
    }

    /// [`HookHost::explain`] for a question about a pair. Changes and records nothing. Default: none.
    fn explain_about(
        &mut self,
        _point: &'static HookPoint,
        _world: &World<G>,
        _subject: EntityId,
        _other: EntityId,
    ) -> Vec<(String, i64)> {
        Vec::new()
    }

    /// The components packs keep about `subject`, with their values and what may change them, in component
    /// name order. For the inspector; read-only. Default: none.
    fn describe(&self, _world: &World<G>, _subject: EntityId) -> Vec<PackComponent> {
        Vec::new()
    }

    /// Wall-clock watchdog trips since the last call (DF-019): packs whose call overran the backstop. Not
    /// simulation state: the runtime turns each into a recorded `QuarantinePack` input, so a replay
    /// reproduces the quarantine without a clock. Default: none.
    fn take_overruns(&mut self) -> Vec<Overrun> {
        Vec::new()
    }
}

/// Everything a simulation asks of the installed packs: answers to hook questions ([`HookHost`]) and the
/// delivery of events. Both methods have a default that does nothing, so a host that only answers hooks stays
/// short.
pub trait PackHost<G: Game>: HookHost<G> {
    /// Whether any pack handles events of `kind` (only those are collected). Default: none.
    fn listens(&self, _kind: &str) -> bool {
        false
    }

    /// Delivers `events` (emitted earlier this tick, in emission order, already filtered by
    /// [`PackHost::listens`]) to the pack handlers. Handlers write only through the validated paths; what goes
    /// wrong is reported through `ctx`. Default: nothing.
    fn deliver(&mut self, _ctx: &mut TickCtx<'_, G>, _events: &[Event]) {}
}

/// A pack whose script call ran past the wall-clock watchdog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overrun {
    pub pack: String,
    /// A short, human description (which handler, how long), for the quarantine notice.
    pub reason: String,
}

/// What packs are doing to one pawn through one hook point: each pack's answer and the combined, clamped value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEffect {
    pub point: &'static str,
    pub resolved: i64,
    /// `(pack id, its answer)` in load order.
    pub packs: Vec<(String, i64)>,
}

impl HookEffect {
    /// The effect of the packs' answers at `point`, or `None` when no pack answered.
    pub fn of(point: &'static HookPoint, packs: Vec<(String, i64)>) -> Option<HookEffect> {
        if packs.is_empty() {
            return None;
        }
        let answers: Vec<i64> = packs.iter().map(|(_, v)| *v).collect();
        Some(HookEffect {
            point: point.id,
            resolved: point.resolve(&answers),
            packs,
        })
    }
}

/// One pack component of an entity, as the inspector shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackComponent {
    /// The full name, `<pack>.<component>`.
    pub component: String,
    pub pack: String,
    /// `(field, value)`, stored values over the defaults, by field name.
    pub fields: Vec<(String, i64)>,
    /// What may change it: the systems that declare it in `writes` (`system <pack>.<id>`), then the event kinds
    /// the pack handles (`event <kind>`; a handler may write any component of its own pack).
    pub changed_by: Vec<String>,
}

/// The combined, clamped answer of the packs at `point` for `subject`, or `None` when nothing is installed
/// that answers (so callers keep their normal arithmetic when there are no packs).
pub fn resolved<G: Game, H: HookHost<G> + ?Sized>(
    hooks: &mut Option<Box<H>>,
    point: Option<&'static HookPoint>,
    world: &World<G>,
    subject: EntityId,
) -> Option<i64> {
    let (point, host) = (point?, hooks.as_mut()?);
    let answers = host.ask(point, world, subject);
    if answers.is_empty() {
        None
    } else {
        Some(point.resolve(&answers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combiners_combine() {
        assert_eq!(Combiner::Sum.combine(&[1, 2, 3], 0), 6);
        assert_eq!(Combiner::Min.combine(&[4, 2, 9], 0), 2);
        assert_eq!(Combiner::Max.combine(&[4, 2, 9], 0), 9);
        assert_eq!(Combiner::FirstWins.combine(&[7, 8], 0), 7);
        assert_eq!(Combiner::ProductPermille.combine(&[500, 500], 1000), 250);
        assert_eq!(Combiner::Sum.combine(&[], 42), 42);
        assert_eq!(Combiner::Sum.combine(&[i64::MAX, 5], 0), i64::MAX);
        assert_eq!(
            Combiner::ProductPermille.combine(&[i64::MAX, i64::MAX], 1000),
            i64::MAX
        );
    }
}
