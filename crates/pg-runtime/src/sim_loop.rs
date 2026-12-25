//! Playground's side of the simulation loop ([`ob_runtime::sim_loop`]): what the UI is shown of a town, and the
//! lines residents say, which are prepared outside the simulation (Blueprint §6.1, §9.4).

pub use ob_runtime::sim_loop::{LoopConfig, LoopEvent};

use crate::dialogue::DialogueHook;
use crate::snapshot::RenderSnapshot;
use ob_content::events::EventCatalog;
use ob_runtime::sim_loop::{LoopGame, LoopStatus};
use pg_core::id::EntityId;
use pg_core::pipeline::Event;
use pg_core::sim::Sim;
use pg_core::world::{Playground, WorldState};
use pg_persist::PlaygroundSaves;
use pg_ui_model::journal::JournalEntry;
use std::sync::{Arc, Mutex};

pub type SimLoop = ob_runtime::sim_loop::SimLoop<TownLoop>;
pub type LoopServices = ob_runtime::sim_loop::LoopServices<Playground>;
pub type Control = ob_runtime::sim_loop::Control<Playground>;

/// The resident the inspector looks at (set by the controller; `None` inside means nobody).
pub type Focus = Arc<Mutex<Option<EntityId>>>;

/// The journal at one moment: how to notice a newer one, and what its window shows.
type Journal = ((usize, Option<u64>), Arc<Vec<JournalEntry>>);

/// Playground in the loop. The default has no dialogue and nobody to look at.
#[derive(Default)]
pub struct TownLoop {
    /// Prepares the lines of conversations someone can hear (milestone 1.5).
    dialogue: Option<DialogueHook>,
    focus: Option<Focus>,
    /// What happened in the town worth noticing (milestone 1.7), as last read.
    journal: Option<Journal>,
}

fn read_journal(world: &WorldState) -> Journal {
    (
        crate::journal::stamp(world),
        Arc::new(crate::journal::view(world)),
    )
}

impl TownLoop {
    pub fn new(dialogue: DialogueHook, focus: Focus) -> TownLoop {
        TownLoop {
            dialogue: Some(dialogue),
            focus: Some(focus),
            journal: None,
        }
    }

    fn focused(&self) -> Option<EntityId> {
        *self.focus.as_ref()?.lock().ok()?
    }

    fn bubbles(&self, tick: u64) -> Vec<(EntityId, String)> {
        self.dialogue
            .as_ref()
            .map_or_else(Vec::new, |d| d.bubbles(tick))
    }
}

impl LoopGame for TownLoop {
    type Game = Playground;
    type Saves = PlaygroundSaves;
    type View = RenderSnapshot;

    fn catalog() -> &'static EventCatalog {
        pg_core::events::catalog()
    }

    fn view(
        &mut self,
        sim: &mut Sim,
        status: LoopStatus<'_>,
        previous: Option<&RenderSnapshot>,
        events: &[Event],
    ) -> RenderSnapshot {
        let world = sim.world();
        let (_, journal) = self.journal.get_or_insert_with(|| read_journal(world));
        let journal = Arc::clone(journal);
        let mut snap =
            RenderSnapshot::build(world, status.run, previous, events, status.checkpoint_hash);
        snap.journal = journal;
        snap.bubbles = self.bubbles(snap.tick);
        snap.resident = self
            .focused()
            .and_then(|f| crate::inspect::resident_view(sim, f));
        snap.keyframes = status.keyframes;
        snap.keyframe_hash = status.keyframe_hash;
        snap
    }

    /// Lines residents say were made outside the simulation, so they enter it as inputs here.
    fn after_tick(&mut self, sim: &mut Sim, tick: u64, events: &[Event]) -> bool {
        let stamp = crate::journal::stamp(sim.world());
        let news = self.journal.as_ref().is_none_or(|(old, _)| *old != stamp);
        if news {
            self.journal = Some(read_journal(sim.world()));
        }
        if let Some(d) = &self.dialogue {
            d.after_tick(events, sim, tick);
        }
        news
    }

    fn rewound(&mut self) {
        self.journal = None;
    }

    fn outdated(&self, tick: u64, shown: &RenderSnapshot) -> bool {
        self.focused() != shown.resident.as_ref().map(|r| r.id) || !self.bubbles(tick).is_empty()
    }

    fn recent_events(view: &RenderSnapshot) -> &[Event] {
        &view.recent_events
    }
}

#[cfg(test)]
mod tests;
