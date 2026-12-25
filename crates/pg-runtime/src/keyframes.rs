//! Keyframe snapshots, time scrub and shadow verification (suggestions S-029 and S-030, Blueprint §6.4).
//!
//! * A [`KeyframeRing`] keeps a bounded number of full snapshots, one per `interval` ticks, each with its
//!   state hash and the length of the input log at that moment.
//! * [`rewind`] restores the newest keyframe at or before a target tick and replays the logged inputs
//!   forward to it: the dev overlay's time-scrub, and the start state of a crash bundle.
//! * [`verify_span`] re-simulates the span between two keyframes in a **fresh** sim (a different executor
//!   thread count, a freshly built pipeline) and compares the result with the recorded one: a mismatch
//!   means the simulation depended on something other than its inputs. The check is the kernel's
//!   (`pg_core::shadow`); this module builds the sim.

use pg_core::content::ContentSet;
use pg_core::input::StampedInput;
use pg_core::pipeline::Pipeline;
pub use pg_core::shadow::ShadowOutcome;
use pg_core::sim::{Sim, SimSnapshot, TownSim};
use pg_core::time::ClockOverflow;
use pg_core::world::{Playground, WorldState};
use std::collections::VecDeque;
use std::sync::Arc;

use crate::exec::ScopedThreads;

type PipelineFn = dyn Fn() -> Pipeline + Send + Sync;

/// Builds sims with a fixed configuration, so a restored or shadow sim is configured like the original.
#[derive(Clone)]
pub struct SimFactory {
    pipeline: Arc<PipelineFn>,
    content: Option<Arc<ContentSet>>,
    threads: usize,
    profiler: Option<crate::profile::Profiler>,
    /// Script packs to run, taken from the content; `None` when there are none or safe mode is on.
    scripts: Option<Arc<Vec<pg_script::host::ScriptPackInput>>>,
    script_limits: pg_script::host::ScriptLimits,
    meter: Option<Arc<pg_script::host::ScriptMeter>>,
}

impl SimFactory {
    /// The dev pipeline (the dev plan source and scaffolding systems).
    pub fn dev(content: Option<Arc<ContentSet>>, threads: usize) -> SimFactory {
        SimFactory::with_pipeline(
            Arc::new(|| {
                let mut p = Pipeline::new();
                pg_core::dev::install(&mut p);
                p
            }),
            content,
            threads,
        )
    }

    pub fn with_pipeline(
        pipeline: Arc<PipelineFn>,
        content: Option<Arc<ContentSet>>,
        threads: usize,
    ) -> SimFactory {
        let scripts = content.as_ref().and_then(|c| {
            let packs: Vec<_> = c
                .script_packs()
                .iter()
                .map(pg_script::host::ScriptPackInput::from_content)
                .collect();
            (!packs.is_empty()).then(|| Arc::new(packs))
        });
        SimFactory {
            pipeline,
            content,
            threads: threads.max(1),
            profiler: None,
            scripts,
            script_limits: pg_script::host::ScriptLimits::default(),
            meter: None,
        }
    }

    /// The same factory with every script host it builds recording handler costs into `meter`.
    pub fn with_meter(&self, meter: Option<Arc<pg_script::host::ScriptMeter>>) -> SimFactory {
        SimFactory {
            meter,
            ..self.clone()
        }
    }

    /// Safe mode (Blueprint §23.10): the same factory with every script switched off. Pack data stays in the
    /// world as inert orphans.
    pub fn safe_mode(&self) -> SimFactory {
        SimFactory {
            scripts: None,
            ..self.clone()
        }
    }

    pub fn with_script_limits(&self, limits: pg_script::host::ScriptLimits) -> SimFactory {
        SimFactory {
            script_limits: limits,
            ..self.clone()
        }
    }

    /// Whether this factory runs any scripts.
    pub fn runs_scripts(&self) -> bool {
        self.scripts.is_some()
    }

    /// The same factory with every pipeline it builds timed by `profiler`.
    pub fn with_profiler(&self, profiler: Option<crate::profile::Profiler>) -> SimFactory {
        SimFactory {
            profiler,
            ..self.clone()
        }
    }

    /// A fresh pipeline, with a fresh script host (and so fresh VMs) when packs have scripts: restoring a
    /// snapshot, rewinding and shadow verification all rebuild every VM, which the VM-reload tests rely on.
    fn build_pipeline(&self, seed: u64) -> (Pipeline, Option<pg_script::host::HostHooks>) {
        let mut p = (self.pipeline)();
        let hooks = self.scripts.as_ref().and_then(|packs| {
            pg_script::host::attach_with_meter(
                packs,
                seed,
                self.script_limits.clone(),
                self.meter.clone(),
                &mut p,
            )
            .ok()
            .map(|(_, h)| h)
        });
        if let Some(prof) = &self.profiler {
            p.set_probe(Some(prof.probe()));
        }
        (p, hooks)
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// The same factory with a different executor thread count.
    pub fn with_threads(&self, threads: usize) -> SimFactory {
        SimFactory {
            threads: threads.max(1),
            ..self.clone()
        }
    }

    fn configure(&self, mut sim: Sim, hooks: Option<pg_script::host::HostHooks>) -> Sim {
        if let Some(c) = &self.content {
            sim = sim.with_content(Arc::clone(c));
        }
        if let Some(h) = hooks {
            sim.set_hooks(Some(Box::new(h)));
        }
        sim.set_executor(Box::new(ScopedThreads::new(self.threads)));
        sim
    }

    pub fn new_sim(&self, world: WorldState) -> Sim {
        let (p, hooks) = self.build_pipeline(world.seed().0);
        self.configure(Sim::new(world, p), hooks)
    }

    pub fn restore(&self, snapshot: SimSnapshot) -> Sim {
        let (p, hooks) = self.build_pipeline(snapshot.world.seed().0);
        self.configure(Sim::restore(snapshot, p), hooks)
    }
}

pub type Keyframe = pg_core::shadow::Keyframe<Playground>;

/// A bounded ring of keyframes, taken every `interval` ticks.
pub struct KeyframeRing {
    interval: u64,
    capacity: usize,
    frames: VecDeque<Keyframe>,
}

impl KeyframeRing {
    pub fn new(interval_ticks: u64, capacity: usize) -> KeyframeRing {
        KeyframeRing {
            interval: interval_ticks.max(1),
            capacity: capacity.max(1),
            frames: VecDeque::new(),
        }
    }

    /// Whether a keyframe is due at `tick`.
    pub fn due(&self, tick: u64) -> bool {
        self.frames
            .back()
            .is_none_or(|k| tick >= k.tick + self.interval)
    }

    pub fn push(&mut self, k: Keyframe) {
        while self.frames.len() >= self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(k);
    }

    pub fn latest(&self) -> Option<&Keyframe> {
        self.frames.back()
    }

    /// The newest keyframe at or before `tick`.
    pub fn at_or_before(&self, tick: u64) -> Option<&Keyframe> {
        self.frames.iter().rev().find(|k| k.tick <= tick)
    }

    /// The keyframe immediately before the newest one.
    pub fn previous(&self) -> Option<&Keyframe> {
        let n = self.frames.len();
        n.checked_sub(2).and_then(|i| self.frames.get(i))
    }

    pub fn ticks(&self) -> Vec<u64> {
        self.frames.iter().map(|k| k.tick).collect()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Forgets keyframes newer than `tick` (after a rewind the future is gone).
    pub fn truncate_after(&mut self, tick: u64) {
        while self.frames.back().is_some_and(|k| k.tick > tick) {
            self.frames.pop_back();
        }
    }
}

#[derive(Debug)]
pub enum RewindError {
    NoKeyframe,
    Submit(String),
    Clock,
}

impl std::fmt::Display for RewindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RewindError::NoKeyframe => write!(f, "no keyframe at or before that tick"),
            RewindError::Submit(e) => write!(f, "could not replay a logged input: {e}"),
            RewindError::Clock => write!(f, "the clock overflowed"),
        }
    }
}

impl std::error::Error for RewindError {}

impl From<ClockOverflow> for RewindError {
    fn from(_: ClockOverflow) -> Self {
        RewindError::Clock
    }
}

/// Rebuilds the sim as it was at `target`: the newest keyframe at or before it, plus the logged inputs
/// replayed forward. Keyframes after `target` are discarded by the caller.
pub fn rewind(
    factory: &SimFactory,
    ring: &KeyframeRing,
    log: &[StampedInput],
    target: u64,
) -> Result<Sim, RewindError> {
    let kf = ring.at_or_before(target).ok_or(RewindError::NoKeyframe)?;
    let mut sim = factory.restore(kf.snapshot.clone());
    for s in kf.inputs_since(log, target) {
        sim.submit(s.tick, s.input.clone())
            .map_err(|e| RewindError::Submit(e.to_string()))?;
    }
    let steps = target - kf.tick;
    sim.run_ticks(steps)?;
    Ok(sim)
}

/// Re-simulates `from -> to` in a sim built by `factory` and compares with `to`'s recorded hashes.
pub fn verify_span(
    factory: &SimFactory,
    from: &Keyframe,
    log: &[StampedInput],
    to: &Keyframe,
) -> ShadowOutcome {
    pg_core::shadow::verify_span(|snapshot| factory.restore(snapshot), from, log, to)
}

#[cfg(test)]
mod tests;
