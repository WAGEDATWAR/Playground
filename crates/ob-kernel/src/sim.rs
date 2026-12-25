//! The simulation driver: one `step()` is one tick (Blueprint §6.2).
//!
//! 1. Apply the inputs stamped with the current tick, in `(kind, actor, seq)` order.
//! 2. Advance the clock and ask the game's calendar about the tick entered.
//! 3. Run the pipeline's due systems in their fixed order.
//! 4. At a checkpoint of the calendar, record the state hash.
//! 5. Return a [`TickReport`].
//!
//! `Sim` owns no clock and no randomness source; the runtime decides when to call `step()`. It also owns
//! the derived services the game's systems use, the installed script host and, optionally, the loaded content
//! that commands may need.

use crate::calendar::Calendar;
use crate::event::Event;
use crate::game::Game;
use crate::hash::{combine_table_hashes, StateHash};
use crate::hooks::{HookEffect, Overrun, PackComponent, PackHost};
use crate::id::EntityId;
use crate::input::{InputQueue, SimInput, StampedInput, SubmitError};
use crate::pipeline::{Hooks, Pipeline, TickReport};
use crate::tick::ClockOverflow;
use crate::world::World;
use std::sync::Arc;

/// The state hash recorded on a tick that crossed the calendar's checkpoint ([`Calendar::CHECKPOINT`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    /// The number of the period that just began ([`Calendar::period`]).
    pub period: u64,
    /// The tick it began on.
    pub tick: u64,
    /// The combined state hash.
    pub hash: StateHash,
    /// The per-table hashes it was combined from, so a divergence can be localized.
    pub tables: Vec<(&'static str, StateHash)>,
}

/// Everything needed to resume a run: the world plus inputs that are queued but not yet applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimSnapshot<G: Game> {
    pub world: World<G>,
    pub pending: Vec<StampedInput<G>>,
    pub next_seq: u64,
}

pub struct Sim<G: Game> {
    world: World<G>,
    pipeline: Pipeline<G>,
    queue: InputQueue<G>,
    applied: Vec<StampedInput<G>>,
    checkpoints: Vec<Checkpoint>,
    trace: bool,
    services: G::Services,
    hooks: Hooks<G>,
    content: Option<Arc<G::Content>>,
}

impl<G: Game> Sim<G> {
    pub fn new(world: World<G>, pipeline: Pipeline<G>) -> Sim<G> {
        Sim {
            world,
            pipeline,
            queue: InputQueue::new(),
            applied: Vec::new(),
            checkpoints: Vec::new(),
            trace: false,
            services: G::Services::default(),
            hooks: None,
            content: None,
        }
    }

    /// Gives the sim loaded content, and lets the game adapt its pipeline to it ([`Game::install_content`]).
    pub fn with_content(mut self, content: Arc<G::Content>) -> Sim<G> {
        G::install_content(&mut self.pipeline, &content);
        self.content = Some(content);
        self
    }

    pub fn content(&self) -> Option<&Arc<G::Content>> {
        self.content.as_ref()
    }

    /// The game's derived helpers. They change how fast a result is computed, never the result.
    pub fn services(&self) -> &G::Services {
        &self.services
    }

    pub fn services_mut(&mut self) -> &mut G::Services {
        &mut self.services
    }

    /// What packs are doing to `subject` right now, hook point by hook point (only points some pack answers).
    /// Read-only in effect: it asks the hooks in the way that records nothing (`HookHost::explain`), for the
    /// inspector; the simulation itself never calls it.
    pub fn explain_hooks(&mut self, subject: EntityId) -> Vec<HookEffect> {
        let Some(host) = self.hooks.as_mut() else {
            return Vec::new();
        };
        G::hook_points()
            .iter()
            .filter(|p| !p.pair)
            .filter_map(|p| HookEffect::of(p, host.explain(p, &self.world, subject)))
            .collect()
    }

    /// [`Sim::explain_hooks`] for the questions asked about a pair: what packs would answer about `subject`
    /// when `other` is the second entity, leaving out points where the answers together change nothing.
    /// Read-only in the same way.
    pub fn explain_hooks_about(&mut self, subject: EntityId, other: EntityId) -> Vec<HookEffect> {
        let Some(host) = self.hooks.as_mut() else {
            return Vec::new();
        };
        G::hook_points()
            .iter()
            .filter(|p| p.pair)
            .filter_map(|p| {
                HookEffect::of(p, host.explain_about(p, &self.world, subject, other))
                    .filter(|e| e.resolved != p.default)
            })
            .collect()
    }

    /// The components packs keep about `subject` and what may change them, for the inspector.
    pub fn pack_components(&self, subject: EntityId) -> Vec<PackComponent> {
        self.hooks
            .as_ref()
            .map(|h| h.describe(&self.world, subject))
            .unwrap_or_default()
    }

    /// Installs the host that answers pack hooks and delivers events to packs (the script host).
    pub fn set_hooks(&mut self, hooks: Option<Box<dyn PackHost<G>>>) {
        self.hooks = hooks;
    }

    /// Wall-clock watchdog trips the hook host saw since the last call (DF-019). The runtime submits each as
    /// a [`crate::input::KernelCommand::QuarantinePack`] input for the next tick; a replay or shadow sim never
    /// calls this, so its own timing cannot change what it simulates.
    pub fn take_overruns(&mut self) -> Vec<Overrun> {
        self.hooks
            .as_mut()
            .map(|h| h.take_overruns())
            .unwrap_or_default()
    }

    /// Records the ids of the systems that ran in each `TickReport`.
    pub fn set_trace(&mut self, on: bool) {
        self.trace = on;
    }

    pub fn world(&self) -> &World<G> {
        &self.world
    }

    pub fn pipeline(&self) -> &Pipeline<G> {
        &self.pipeline
    }

    /// Inputs applied so far, in application order. This is the replay log's input list.
    pub fn applied_inputs(&self) -> &[StampedInput<G>] {
        &self.applied
    }

    pub fn checkpoints(&self) -> &[Checkpoint] {
        &self.checkpoints
    }

    /// Queues `input` to apply when the clock is at `tick`.
    pub fn submit(&mut self, tick: u64, input: SimInput<G>) -> Result<(), SubmitError> {
        self.queue
            .submit(self.world.clock.tick(), tick, input)
            .map(|_| ())
    }

    /// Queues `input` for the very next step.
    pub fn submit_now(&mut self, input: SimInput<G>) -> Result<(), SubmitError> {
        self.submit(self.world.clock.tick(), input)
    }

    pub fn snapshot(&self) -> SimSnapshot<G> {
        let (pending, next_seq) = self.queue.snapshot();
        SimSnapshot {
            world: self.world.clone(),
            pending,
            next_seq,
        }
    }

    /// Resumes from a snapshot with the given pipeline (which must be configured like the original).
    /// Derived state is rebuilt.
    pub fn restore(snapshot: SimSnapshot<G>, pipeline: Pipeline<G>) -> Sim<G> {
        let mut world = snapshot.world;
        world.rebuild_derived();
        let mut sim = Sim::new(world, pipeline);
        sim.queue = InputQueue::restore(snapshot.next_seq, snapshot.pending);
        sim
    }

    /// Advances the world by one tick.
    pub fn step(&mut self) -> Result<TickReport<G>, ClockOverflow> {
        // 1. Apply the inputs due on the current tick.
        let due = self.queue.drain_for(self.world.clock.tick());
        let mut events: Vec<Event> = Vec::new();
        for s in &due {
            s.input.apply(
                &mut self.world,
                self.content.as_deref(),
                s.tick,
                &mut events,
            );
        }
        let inputs_applied = u32::try_from(due.len()).unwrap_or(u32::MAX);
        self.applied.extend(due);

        // 2. Advance the clock; the calendar describes the tick just entered.
        self.world.clock.advance()?;
        let tick = self.world.clock.tick();
        let flags = G::Calendar::read(&self.world);

        // 3. Systems.
        let mut report = TickReport::new(tick, flags);
        report.inputs_applied = inputs_applied;
        report.events = events;
        self.pipeline.run(
            &mut self.world,
            &mut report,
            &mut self.services,
            &mut self.hooks,
            self.trace,
        );

        // Debug builds check every event against the game's catalog (S-022): a drifting emitter fails fast.
        #[cfg(debug_assertions)]
        {
            let problems = G::check_events(&report.events);
            debug_assert!(problems.is_empty(), "invalid events: {problems:?}");
        }

        // 4. Checkpoint: record the state hash.
        if flags.crossed(G::Calendar::CHECKPOINT) {
            let tables = self.world.table_hashes();
            let hash = combine_table_hashes(tables.iter().map(|(name, h)| (*name, *h)));
            report.checkpoint = Some(hash);
            self.checkpoints.push(Checkpoint {
                period: flags.period(),
                tick,
                hash,
                tables,
            });
        }
        Ok(report)
    }

    /// Steps `ticks` times.
    pub fn run_ticks(&mut self, ticks: u64) -> Result<(), ClockOverflow> {
        for _ in 0..ticks {
            self.step()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
