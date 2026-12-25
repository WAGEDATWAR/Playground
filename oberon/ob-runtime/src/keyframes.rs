//! Keyframe snapshots, time scrub and shadow verification (suggestions S-029 and S-030, Blueprint §6.4).
//!
//! * A [`KeyframeRing`] keeps a bounded number of full snapshots, one per `interval` ticks, each with its
//!   state hash and the length of the input log at that moment.
//! * [`rewind`] restores the newest keyframe at or before a target tick and replays the logged inputs
//!   forward to it: the dev overlay's time-scrub, and the start state of a crash bundle.
//! * [`verify_span`] re-simulates the span between two keyframes in a **fresh** sim (a different executor
//!   thread count, a freshly built pipeline) and compares the result with the recorded one: a mismatch
//!   means the simulation depended on something other than its inputs. The check is the kernel's
//!   (`ob_kernel::shadow`); this module builds the sim.

use crate::profile::Profiler;
use ob_kernel::game::Game;
use ob_kernel::hooks::PackHost;
use ob_kernel::input::StampedInput;
use ob_kernel::pipeline::Pipeline;
pub use ob_kernel::shadow::{Keyframe, ShadowOutcome};
use ob_kernel::sim::{Sim, SimSnapshot};
use ob_kernel::tick::ClockOverflow;
use ob_kernel::world::World;
use ob_script::host::{attach_with_meter, ScriptLimits, ScriptMeter, ScriptPackInput};
use ob_script::ScriptBinding;
use std::collections::VecDeque;
use std::sync::Arc;

/// Builds the pipeline a sim starts with.
pub type PipelineFn<G> = dyn Fn() -> Pipeline<G> + Send + Sync;

/// Builds a script host for one sim. A plain function, so a factory need not name the game's [`ScriptBinding`].
type AttachFn<G> = fn(
    &[ScriptPackInput],
    u64,
    ScriptLimits,
    Option<Arc<ScriptMeter>>,
    &mut Pipeline<G>,
) -> Option<Box<dyn PackHost<G>>>;

fn attach_scripts<B: ScriptBinding>(
    packs: &[ScriptPackInput],
    seed: u64,
    limits: ScriptLimits,
    meter: Option<Arc<ScriptMeter>>,
    pipeline: &mut Pipeline<B::Game>,
) -> Option<Box<dyn PackHost<B::Game>>> {
    let (_, hooks) = attach_with_meter::<B>(packs, seed, limits, meter, pipeline).ok()?;
    Some(Box::new(hooks))
}

/// Script packs, and how the game runs them.
struct Scripts<G: Game> {
    packs: Vec<ScriptPackInput>,
    attach: AttachFn<G>,
}

/// Builds sims with a fixed configuration, so a restored or shadow sim is configured like the original.
pub struct SimFactory<G: Game> {
    pipeline: Arc<PipelineFn<G>>,
    content: Option<Arc<G::Content>>,
    threads: usize,
    /// Gives a new sim's services the thread count.
    use_threads: Option<fn(&mut Sim<G>, usize)>,
    profiler: Option<Profiler>,
    /// `None` when there are no script packs or safe mode is on.
    scripts: Option<Arc<Scripts<G>>>,
    script_limits: ScriptLimits,
    meter: Option<Arc<ScriptMeter>>,
}

// Written out because a derived one would ask for `G::Content: Clone`.
impl<G: Game> Clone for SimFactory<G> {
    fn clone(&self) -> SimFactory<G> {
        SimFactory {
            pipeline: Arc::clone(&self.pipeline),
            content: self.content.clone(),
            threads: self.threads,
            use_threads: self.use_threads,
            profiler: self.profiler.clone(),
            scripts: self.scripts.clone(),
            script_limits: self.script_limits.clone(),
            meter: self.meter.clone(),
        }
    }
}

impl<G: Game> SimFactory<G> {
    /// Sims with this pipeline, without content or scripts, on one thread.
    pub fn new(pipeline: Arc<PipelineFn<G>>) -> SimFactory<G> {
        SimFactory {
            pipeline,
            content: None,
            threads: 1,
            use_threads: None,
            profiler: None,
            scripts: None,
            script_limits: ScriptLimits::default(),
            meter: None,
        }
    }

    pub fn with_content(self, content: Option<Arc<G::Content>>) -> SimFactory<G> {
        SimFactory { content, ..self }
    }

    /// The same factory running the scripts of `packs` through the game's binding.
    pub fn with_scripts<B: ScriptBinding<Game = G>>(
        self,
        packs: Vec<ScriptPackInput>,
    ) -> SimFactory<G> {
        let scripts = (!packs.is_empty()).then(|| {
            Arc::new(Scripts {
                packs,
                attach: attach_scripts::<B>,
            })
        });
        SimFactory { scripts, ..self }
    }

    /// How a game that spreads work over threads is told their number. It is called for every new sim, and must
    /// never change a result: shadow verification compares runs with different counts.
    pub fn with_thread_setup(self, setup: fn(&mut Sim<G>, usize)) -> SimFactory<G> {
        SimFactory {
            use_threads: Some(setup),
            ..self
        }
    }

    /// The same factory with every script host it builds recording handler costs into `meter`.
    pub fn with_meter(&self, meter: Option<Arc<ScriptMeter>>) -> SimFactory<G> {
        SimFactory {
            meter,
            ..self.clone()
        }
    }

    /// Safe mode (Blueprint §23.10): the same factory with every script switched off. Pack data stays in the
    /// world as inert orphans.
    pub fn safe_mode(&self) -> SimFactory<G> {
        SimFactory {
            scripts: None,
            ..self.clone()
        }
    }

    pub fn with_script_limits(&self, limits: ScriptLimits) -> SimFactory<G> {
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
    pub fn with_profiler(&self, profiler: Option<Profiler>) -> SimFactory<G> {
        SimFactory {
            profiler,
            ..self.clone()
        }
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// The same factory with a different thread count.
    pub fn with_threads(&self, threads: usize) -> SimFactory<G> {
        SimFactory {
            threads: threads.max(1),
            ..self.clone()
        }
    }

    /// A fresh pipeline, with a fresh script host (and so fresh VMs) when packs have scripts: restoring a
    /// snapshot, rewinding and shadow verification all rebuild every VM, which the VM-reload tests rely on.
    fn build_pipeline(&self, seed: u64) -> (Pipeline<G>, Option<Box<dyn PackHost<G>>>) {
        let mut p = (self.pipeline)();
        let hooks = self.scripts.as_ref().and_then(|s| {
            (s.attach)(
                &s.packs,
                seed,
                self.script_limits.clone(),
                self.meter.clone(),
                &mut p,
            )
        });
        if let Some(prof) = &self.profiler {
            p.set_probe(Some(prof.probe()));
        }
        (p, hooks)
    }

    fn configure(&self, mut sim: Sim<G>, hooks: Option<Box<dyn PackHost<G>>>) -> Sim<G> {
        if let Some(c) = &self.content {
            sim = sim.with_content(Arc::clone(c));
        }
        if hooks.is_some() {
            sim.set_hooks(hooks);
        }
        if let Some(setup) = self.use_threads {
            setup(&mut sim, self.threads);
        }
        sim
    }

    pub fn new_sim(&self, world: World<G>) -> Sim<G> {
        let (p, hooks) = self.build_pipeline(world.seed().0);
        self.configure(Sim::new(world, p), hooks)
    }

    pub fn restore(&self, snapshot: SimSnapshot<G>) -> Sim<G> {
        let (p, hooks) = self.build_pipeline(snapshot.world.seed().0);
        self.configure(Sim::restore(snapshot, p), hooks)
    }
}

/// A bounded ring of keyframes, taken every `interval` ticks.
pub struct KeyframeRing<G: Game> {
    interval: u64,
    capacity: usize,
    frames: VecDeque<Keyframe<G>>,
}

impl<G: Game> KeyframeRing<G> {
    pub fn new(interval_ticks: u64, capacity: usize) -> KeyframeRing<G> {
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

    pub fn push(&mut self, k: Keyframe<G>) {
        while self.frames.len() >= self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(k);
    }

    pub fn latest(&self) -> Option<&Keyframe<G>> {
        self.frames.back()
    }

    /// The newest keyframe at or before `tick`.
    pub fn at_or_before(&self, tick: u64) -> Option<&Keyframe<G>> {
        self.frames.iter().rev().find(|k| k.tick <= tick)
    }

    /// The keyframe immediately before the newest one.
    pub fn previous(&self) -> Option<&Keyframe<G>> {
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
pub fn rewind<G: Game>(
    factory: &SimFactory<G>,
    ring: &KeyframeRing<G>,
    log: &[StampedInput<G>],
    target: u64,
) -> Result<Sim<G>, RewindError> {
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
pub fn verify_span<G: Game>(
    factory: &SimFactory<G>,
    from: &Keyframe<G>,
    log: &[StampedInput<G>],
    to: &Keyframe<G>,
) -> ShadowOutcome {
    ob_kernel::shadow::verify_span(|snapshot| factory.restore(snapshot), from, log, to)
}

#[cfg(test)]
mod tests;
