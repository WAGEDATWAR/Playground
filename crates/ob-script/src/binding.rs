//! What a game tells the script host about itself.
//!
//! The host knows entities, components, cadences and hook points. It does not know that a pawn has needs or that a
//! day has minutes: it asks a [`ScriptBinding`]. A game implements it on a small marker type beside its other
//! script code, so the kernel's `Game` and the crate it lives in never see a scripting VM.

use crate::vm::{GameSpec, Val};
use ob_api::{Api, ApiFn};
use ob_content::events::EventCatalog;
use ob_kernel::event::Event;
use ob_kernel::game::Game;
use ob_kernel::id::{EntityId, KindId};
use ob_kernel::pipeline::Pipeline;
use ob_kernel::world::World;

/// One game's side of the script host.
///
/// Everything here must be a pure function of its arguments: what scripts see decides what they do to the world.
pub trait ScriptBinding: 'static {
    type Game: Game;

    /// What a game function's registration becomes, ready to be installed. `()` for a game with no functions of
    /// its own.
    type Registration: Clone + Send + 'static;

    /// The key under which hooks and event handlers find the entity they are asked about (`ctx.pawn`).
    const SUBJECT: &'static str;

    /// The scripting API packs of this game see.
    fn api() -> &'static Api;

    /// The kinds of entity a pack may put components on and query, by the name packs use.
    fn kinds() -> &'static [(&'static str, KindId)];

    /// Every live entity of `kind`, in id order. Only called with a kind from [`ScriptBinding::kinds`].
    fn entities(world: &World<Self::Game>, kind: KindId) -> Vec<EntityId>;

    /// What a script may read about `entity` besides its id, kind and components.
    fn entity_fields(world: &World<Self::Game>, entity: EntityId) -> Vec<(&'static str, Val)>;

    /// What a script may read about the current tick besides its number.
    fn calendar_fields(now: &<Self::Game as Game>::Calendar) -> Vec<(&'static str, Val)>;

    /// The live entity `event` is about, if there is one: its handlers find it under [`ScriptBinding::SUBJECT`].
    fn event_subject(world: &World<Self::Game>, event: &Event) -> Option<EntityId>;

    /// The events of the game, which packs may handle by name.
    fn events() -> &'static EventCatalog;

    /// Checks what a pack passed to one of the game's own functions, while its script runs: an error is
    /// raised in the script, as for the engine's functions. Returns what to call it in messages (`action 'stretch'`), which no other registration of the
    /// pack may share. Read the value with [`crate::parse`], which gives hints for misspelt names.
    fn check(function: &ApiFn, _value: &Val) -> Result<String, String> {
        Err(format!("{} takes no registrations", function.path()))
    }

    /// Turns a checked registration of `pack` into what the game installs.
    fn convert(_pack: &str, spec: &GameSpec) -> Result<Self::Registration, String> {
        Err(format!("{} cannot be registered", spec.label))
    }

    /// Checks the registrations of every pack so far together, the newest last. An error refuses the newest pack.
    fn check_all(_all: &[Self::Registration]) -> Result<(), String> {
        Ok(())
    }

    /// Installs every pack's registrations. Called once per pipeline, before the packs' systems are added, and
    /// only when there are any.
    fn install(
        _pipeline: &mut Pipeline<Self::Game>,
        _all: Vec<Self::Registration>,
    ) -> Result<(), String> {
        Ok(())
    }
}
