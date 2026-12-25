//! The simulation loop (Blueprint §6.1, §6.4): everything the simulation thread does between frames,
//! written as a plain struct driven by [`SimLoop::frame`], so it can be tested with a fake clock and no
//! threads. [`crate::session::Session`] runs the same struct on a dedicated thread.
//!
//! One frame: apply queued work, turn the real time since the last frame into a whole number of ticks
//! (fixed-step accumulator), run each tick under the panic guard, take keyframes, hand a keyframe pair to
//! shadow verification, poll finished saves, start an autosave if one is due, and publish the
//! game's view. Saves are encoded and written on the worker pool from a clone taken at a tick
//! boundary, so a slow disk never stalls the simulation.

use crate::control::{Accumulator, AutosaveTimer, Effect, RunEvent, RunState};
use crate::guard::{guarded, PanicReport};
use crate::keyframes::{rewind, verify_span, Keyframe, KeyframeRing, ShadowOutcome, SimFactory};
use crate::pool::{JobHandle, WorkerPool};
use crate::publish::SnapshotPublisher;
use ob_content::events::EventCatalog;
use ob_host::{Clock, Level, LogSink, Storage};
use ob_kernel::canon::ToCanon;
use ob_kernel::event::Event;
use ob_kernel::game::Game;
use ob_kernel::input::{KernelCommand, SimInput, StampedInput};
use ob_kernel::replay::{ContentRefRecord, ReplayLog, StartState};
use ob_kernel::sim::{Sim, SimSnapshot};
use ob_kernel::world::World;
use ob_persist::crash::{write_report, CrashInfo};
use ob_persist::logfile::Bundle;
use ob_persist::store::{SaveReport, SlotStore};
use ob_persist::Saves;
use std::sync::Arc;
use std::time::Duration;

/// The game's side of the loop: what it shows the UI, and what it does around a tick that is not simulation.
/// Nothing here may write the world except by submitting inputs, so a run with it replays without it.
pub trait LoopGame: Send + 'static {
    type Game: Game;
    /// The game's saves, crash reports and bundles.
    type Saves: Saves<Game = Self::Game>;
    /// What the UI thread sees of the world.
    type View: Send + Sync + 'static;

    /// The game's events, for their severity and text in the developer console.
    fn catalog() -> &'static EventCatalog;

    /// Builds the view of `sim`. `events` are those since `previous`, the view shown until now.
    fn view(
        &mut self,
        sim: &mut Sim<Self::Game>,
        status: LoopStatus<'_>,
        previous: Option<&Self::View>,
        events: &[Event],
    ) -> Self::View;

    /// Called after every tick with its events. True if the view must be built again.
    fn after_tick(&mut self, _sim: &mut Sim<Self::Game>, _tick: u64, _events: &[Event]) -> bool {
        false
    }

    /// Called when a time scrub has put an earlier world in place of the one ticked so far: whatever the game
    /// remembers about that world is out of date.
    fn rewound(&mut self) {}

    /// Whether something outside the world (what the player looks at) made `shown` out of date.
    fn outdated(&self, _tick: u64, _shown: &Self::View) -> bool {
        false
    }

    /// The newest events a view holds, oldest first, for a crash report.
    fn recent_events(_view: &Self::View) -> &[Event] {
        &[]
    }
}

/// What the loop knows and a view may show.
#[derive(Clone, Debug)]
pub struct LoopStatus<'a> {
    pub run: RunState,
    /// First 8 hex characters of the state hash at the last checkpoint; empty before the first.
    pub checkpoint_hash: &'a str,
    /// Ticks of the keyframes held, oldest first.
    pub keyframes: Vec<u64>,
    /// First 8 hex characters of the newest keyframe's state hash.
    pub keyframe_hash: String,
}

pub struct LoopServices<G: Game> {
    pub clock: Arc<dyn Clock>,
    pub storage: Arc<dyn Storage>,
    pub log: Arc<dyn LogSink>,
    pub pool: Arc<WorkerPool>,
    /// Makes the small picture saved with each generation (suggestion S-024); `None` saves without one.
    pub thumbnailer: Option<Thumbnailer<G>>,
    /// Where the simulation's events and the loop's own messages go for the developer console.
    pub console: Option<ob_host::Console>,
}

/// Renders a world to PNG bytes for the list of saved worlds.
pub type Thumbnailer<G> = Arc<dyn Fn(&World<G>) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Clone, Debug)]
pub struct LoopConfig {
    pub world_id: String,
    pub app_version: String,
    pub content_refs: Vec<ContentRefRecord>,
    pub max_ticks_per_frame: u64,
    pub keyframe_interval_ticks: u64,
    pub keyframe_capacity: usize,
    pub autosave_minutes: u64,
    /// With `Some(n)`, every new keyframe pair is re-simulated with `n` executor threads and compared
    /// (suggestion S-030): for dev and soak runs.
    pub shadow_threads: Option<usize>,
}

impl LoopConfig {
    /// The defaults for the world saved under `world_id`, run by this version of the game.
    pub fn new(world_id: &str, app_version: &str) -> LoopConfig {
        LoopConfig {
            world_id: world_id.to_owned(),
            app_version: app_version.to_owned(),
            content_refs: Vec::new(),
            max_ticks_per_frame: 50,
            keyframe_interval_ticks: 1_800, // three minutes at normal speed
            keyframe_capacity: 24,
            autosave_minutes: 5,
            shadow_threads: None,
        }
    }
}

/// Requests to the loop.
#[derive(Clone, Debug)]
pub enum Control<G: Game> {
    Run(RunEvent),
    Command(G::Command),
    SaveNow,
    /// Time scrub: rebuild the world as it was at this tick (the future is discarded).
    RewindTo(u64),
    SetAutosaveMinutes(u64),
    /// Writes a bug bundle of the running world now (suggestion S-001).
    CutBundle,
}

/// What happened, for the UI and the dev overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoopEvent {
    State(RunState),
    Saved {
        generation: u64,
        tick: u64,
        autosave: bool,
    },
    SaveFailed(String),
    /// Shadow verification re-simulated a span and it matched.
    Verified {
        ticks: u64,
    },
    /// Shadow verification found a difference; the world was paused and a bundle written.
    Diverged {
        at_tick: u64,
        tables: Vec<String>,
        bundle: Option<String>,
    },
    /// A tick panicked; the world is frozen. `report` and `bundle` are storage names.
    Crashed {
        message: String,
        report: Option<String>,
        bundle: Option<String>,
    },
    Rewound {
        to: u64,
    },
    /// A bundle was written (name in storage), or could not be.
    BundleWritten(Option<String>),
    Refused(String),
}

/// Two keyframes and the inputs logged by the second.
type ShadowSpan<G> = (Keyframe<G>, Keyframe<G>, Vec<StampedInput<G>>);

type SaveJob = JobHandle<Result<SaveReport, String>>;

pub struct SimLoop<L: LoopGame> {
    game: L,
    factory: SimFactory<L::Game>,
    sim: Sim<L::Game>,
    ring: KeyframeRing<L::Game>,
    log: Vec<StampedInput<L::Game>>,
    logged: usize,
    state: RunState,
    acc: Accumulator,
    autosave: AutosaveTimer,
    last_frame: Option<Duration>,
    services: LoopServices<L::Game>,
    cfg: LoopConfig,
    publisher: Arc<SnapshotPublisher<L::View>>,
    saves: Vec<(SaveJob, u64, bool)>,
    shadows: Vec<JobHandle<ShadowOutcome>>,
    /// The previous keyframe pair a shadow job was started for, kept to build a bundle on divergence.
    shadow_span: Option<ShadowSpan<L::Game>>,
    checkpoint_hash: String,
    dirty: bool,
}

impl<L: LoopGame> SimLoop<L> {
    /// A loop over `world`, starting **paused** (the player resumes).
    pub fn new(
        factory: SimFactory<L::Game>,
        world: World<L::Game>,
        services: LoopServices<L::Game>,
        mut game: L,
        cfg: LoopConfig,
    ) -> SimLoop<L> {
        let mut sim = factory.restore(SimSnapshot {
            world,
            pending: Vec::new(),
            next_seq: 0,
        });
        let state = RunState::Paused;
        let status = LoopStatus {
            run: state,
            checkpoint_hash: "",
            keyframes: Vec::new(),
            keyframe_hash: String::new(),
        };
        let first = game.view(&mut sim, status, None, &[]);
        let mut ring = KeyframeRing::new(cfg.keyframe_interval_ticks, cfg.keyframe_capacity);
        ring.push(Keyframe::capture(&sim, 0));
        SimLoop {
            game,
            factory,
            sim,
            ring,
            log: Vec::new(),
            logged: 0,
            state,
            acc: Accumulator::new(cfg.max_ticks_per_frame),
            autosave: AutosaveTimer::new(cfg.autosave_minutes),
            last_frame: None,
            services,
            cfg,
            publisher: Arc::new(SnapshotPublisher::new(first)),
            saves: Vec::new(),
            shadows: Vec::new(),
            shadow_span: None,
            checkpoint_hash: String::new(),
            dirty: false,
        }
    }

    pub fn state(&self) -> RunState {
        self.state
    }

    pub fn sim(&self) -> &Sim<L::Game> {
        &self.sim
    }

    pub fn publisher(&self) -> Arc<SnapshotPublisher<L::View>> {
        Arc::clone(&self.publisher)
    }

    pub fn keyframe_ticks(&self) -> Vec<u64> {
        self.ring.ticks()
    }

    pub fn input_log(&self) -> &[StampedInput<L::Game>] {
        &self.log
    }

    fn note(&self, level: Level, text: &str) {
        self.services.log.log(level, text);
    }

    // ---- control -------------------------------------------------------------------------------------

    pub fn control(&mut self, c: Control<L::Game>) -> Vec<LoopEvent> {
        let mut out = Vec::new();
        match c {
            Control::Run(e) => self.run_event(e, &mut out),
            Control::Command(cmd) => {
                if self.state == RunState::Crashed || self.state == RunState::Stopped {
                    out.push(LoopEvent::Refused("the world is not running".to_owned()));
                } else if let Err(e) = self.sim.submit_now(SimInput::Command { actor: None, cmd }) {
                    out.push(LoopEvent::Refused(e.to_string()));
                }
            }
            Control::SaveNow => self.start_save(false),
            Control::RewindTo(t) => self.rewind_to(t, &mut out),
            Control::SetAutosaveMinutes(m) => self.autosave.set_interval_minutes(m),
            Control::CutBundle => {
                let name = self.ring.latest().cloned().and_then(|kf| {
                    let log = self.log.clone();
                    let until = self.sim.world().clock.tick();
                    self.write_bundle(&kf, &log, until, "bundle cut by the developer overlay")
                });
                out.push(LoopEvent::BundleWritten(name));
            }
        }
        out
    }

    fn run_event(&mut self, e: RunEvent, out: &mut Vec<LoopEvent>) {
        let (next, effect) = self.state.on(e);
        if next != self.state {
            self.state = next;
            self.dirty = true;
            out.push(LoopEvent::State(next));
        }
        if effect == Effect::SaveNow {
            self.start_save(false);
        }
    }

    // ---- saving --------------------------------------------------------------------------------------

    fn start_save(&mut self, autosave: bool) {
        let world = self.sim.world().clone();
        let tick = world.clock.tick();
        let storage = Arc::clone(&self.services.storage);
        let thumbnailer = self.services.thumbnailer.clone();
        let (id, refs, iso) = (
            self.cfg.world_id.clone(),
            self.cfg.content_refs.clone(),
            self.services.clock.wall_clock_iso(),
        );
        let job = self.services.pool.submit(move || {
            let thumb = thumbnailer.as_ref().and_then(|f| f(&world));
            SlotStore::<L::Saves>::new(storage.as_ref())
                .save_with(&id, &world, &refs, &iso, thumb.as_deref())
                .map_err(|e| e.to_string())
        });
        self.saves.push((job, tick, autosave));
        self.autosave.saved();
    }

    fn poll_saves(&mut self, out: &mut Vec<LoopEvent>, wait: bool) {
        let mut still = Vec::new();
        for (job, tick, autosave) in std::mem::take(&mut self.saves) {
            let result = if wait {
                job.join()
            } else {
                match job.try_join() {
                    Some(r) => r,
                    None => {
                        still.push((job, tick, autosave));
                        continue;
                    }
                }
            };
            match result {
                Ok(Ok(r)) => out.push(LoopEvent::Saved {
                    generation: r.generation,
                    tick,
                    autosave,
                }),
                Ok(Err(e)) => {
                    self.note(Level::Warn, &format!("save failed: {e}"));
                    out.push(LoopEvent::SaveFailed(e));
                }
                Err(p) => {
                    self.note(Level::Error, &format!("{p}"));
                    out.push(LoopEvent::SaveFailed(p.to_string()));
                }
            }
        }
        self.saves = still;
    }

    /// Waits for every save in flight (used when closing and by tests).
    pub fn finish_saves(&mut self) -> Vec<LoopEvent> {
        let mut out = Vec::new();
        self.poll_saves(&mut out, true);
        out
    }

    // ---- ticking -------------------------------------------------------------------------------------

    /// Sends this tick's events to the developer console at their catalog severities.
    fn to_console(&self, events: &[Event]) {
        if let Some(console) = &self.services.console {
            crate::console::push_events(console, L::catalog(), events);
        }
    }

    fn log_applied(&mut self) {
        let applied = self.sim.applied_inputs();
        self.log
            .extend_from_slice(applied.get(self.logged..).unwrap_or(&[]));
        self.logged = applied.len();
    }

    /// Runs one tick under the guard. False means stop ticking this frame.
    fn tick(&mut self, events: &mut Vec<Event>, out: &mut Vec<LoopEvent>) -> bool {
        let stepped = guarded(|| self.sim.step());
        match stepped {
            Ok(Ok(report)) => {
                if let Some(h) = report.checkpoint {
                    self.checkpoint_hash = h.short();
                }
                self.to_console(&report.events);
                if self
                    .game
                    .after_tick(&mut self.sim, report.tick, &report.events)
                {
                    self.dirty = true;
                }
                events.extend(report.events);
                // The script watchdog (DF-019) reads a clock, so its verdict enters the simulation only as a
                // recorded input on the next tick: the input log, saves and replays then carry it.
                for o in self.sim.take_overruns() {
                    let at = self.sim.world().clock.tick().saturating_add(1);
                    let _ = self.sim.submit(
                        at,
                        SimInput::Kernel {
                            actor: None,
                            cmd: KernelCommand::QuarantinePack {
                                pack: o.pack,
                                reason: o.reason,
                            },
                        },
                    );
                }
                self.log_applied();
                if self.ring.due(self.sim.world().clock.tick()) {
                    self.take_keyframe(out);
                }
                true
            }
            Ok(Err(_)) => {
                out.push(LoopEvent::Refused("the clock overflowed".to_owned()));
                self.run_event(RunEvent::Pause, out);
                false
            }
            Err(p) => {
                self.crash(p, out);
                false
            }
        }
    }

    fn take_keyframe(&mut self, out: &mut Vec<LoopEvent>) {
        let prev = self.ring.latest().cloned();
        let kf = Keyframe::capture(&self.sim, self.log.len());
        self.ring.push(kf.clone());
        if let (Some(threads), Some(prev)) = (self.cfg.shadow_threads, prev) {
            let factory = self.factory.with_threads(threads);
            let log = self.log.clone();
            self.shadow_span = Some((prev.clone(), kf.clone(), log.clone()));
            self.shadows.push(
                self.services
                    .pool
                    .submit(move || verify_span(&factory, &prev, &log, &kf)),
            );
        }
        let _ = out;
    }

    fn handle_shadow(
        &mut self,
        r: Result<ShadowOutcome, crate::pool::JobPanic>,
        out: &mut Vec<LoopEvent>,
    ) {
        match r {
            Ok(ShadowOutcome::Match { ticks }) => out.push(LoopEvent::Verified { ticks }),
            Ok(ShadowOutcome::Mismatch {
                at_tick, tables, ..
            }) => {
                let bundle = self.shadow_span.clone().and_then(|(from, to, log)| {
                    self.write_bundle(
                        &from,
                        &log,
                        to.tick,
                        &format!(
                            "shadow verification diverged at tick {at_tick} in {}",
                            tables.join(", ")
                        ),
                    )
                });
                self.note(
                    Level::Error,
                    &format!("shadow verification diverged at tick {at_tick}"),
                );
                out.push(LoopEvent::Diverged {
                    at_tick,
                    tables,
                    bundle,
                });
                self.run_event(RunEvent::Pause, out);
            }
            Ok(ShadowOutcome::Failed(why)) => out.push(LoopEvent::Refused(format!(
                "shadow verification could not run: {why}"
            ))),
            Err(p) => out.push(LoopEvent::Refused(format!(
                "shadow verification failed: {p}"
            ))),
        }
    }

    fn poll_shadows(&mut self, out: &mut Vec<LoopEvent>) {
        let mut still = Vec::new();
        for job in std::mem::take(&mut self.shadows) {
            match job.try_join() {
                None => still.push(job),
                Some(r) => self.handle_shadow(r, out),
            }
        }
        self.shadows = still;
    }

    /// Waits for shadow jobs (tests and shutdown).
    pub fn finish_shadows(&mut self) -> Vec<LoopEvent> {
        let mut out = Vec::new();
        for job in std::mem::take(&mut self.shadows) {
            let r = job.join();
            self.handle_shadow(r, &mut out);
        }
        out
    }

    // ---- crash and bundles ---------------------------------------------------------------------------

    /// A bundle that replays from `from` for the inputs logged since it, up to `until` ticks.
    fn write_bundle(
        &self,
        from: &Keyframe<L::Game>,
        log: &[StampedInput<L::Game>],
        until: u64,
        note: &str,
    ) -> Option<String> {
        let w = &from.snapshot.world;
        let inputs: Vec<_> = log
            .get(from.log_len..)
            .unwrap_or(&[])
            .iter()
            .filter(|s| s.seq >= from.snapshot.next_seq)
            .cloned()
            .collect();
        let replay = ReplayLog {
            profile: L::Game::PROFILE.to_owned(),
            world_name: w.meta.name.clone(),
            seed_text: w.meta.seed_text.clone(),
            content: self.cfg.content_refs.clone(),
            ticks: until.saturating_sub(from.tick),
            inputs,
            checkpoints: Vec::new(),
            final_hash: String::new(),
            final_tables: Vec::new(),
            start: Some(StartState {
                tick: from.tick,
                world: w.to_canon(),
                pending: from.snapshot.pending.clone(),
                next_seq: from.snapshot.next_seq,
            }),
        };
        let bundle = Bundle::<L::Saves> {
            note: note.to_owned(),
            created_iso: self.services.clock.wall_clock_iso(),
            app_version: self.cfg.app_version.clone(),
            log: replay,
        };
        let name = format!(
            "crash/{}.{}",
            self.services
                .clock
                .wall_clock_iso()
                .replace([':', '.'], "-"),
            L::Saves::NAMES.bundle.extension
        );
        self.services
            .storage
            .write_atomic(&name, &bundle.encode())
            .ok()?;
        Some(name)
    }

    fn crash(&mut self, p: PanicReport, out: &mut Vec<LoopEvent>) {
        self.note(Level::Error, &format!("a tick panicked: {}", p.message));
        if let Some(c) = &self.services.console {
            c.fatal(
                "sim",
                &format!("the world was frozen: a tick panicked: {}", p.message),
            );
        }
        let tick = self.sim.world().clock.tick();
        let shown = self.publisher.latest();
        let recent: Vec<String> = L::recent_events(&shown)
            .iter()
            .rev()
            .take(20)
            .rev()
            .map(|e| format!("@{} {}", e.tick, e.kind))
            .collect();
        let tick_text = tick.to_string();
        let iso = self.services.clock.wall_clock_iso();
        let report = write_report(
            self.services.storage.as_ref(),
            &CrashInfo {
                product: L::Saves::NAMES.product,
                message: &p.message,
                location: p.location.as_deref(),
                backtrace: Some(&p.backtrace),
                app_version: &self.cfg.app_version,
                os: std::env::consts::OS,
                time_iso: &iso,
                recent_log: &recent,
                context: &[("world", &self.cfg.world_id), ("tick", &tick_text)],
            },
            &[],
        )
        .ok();
        let bundle = self.ring.latest().cloned().and_then(|kf| {
            let log = self.log.clone();
            self.write_bundle(
                &kf,
                &log,
                tick + 1,
                &format!("automatic bundle: a tick panicked: {}", p.message),
            )
        });
        self.state = RunState::Crashed;
        self.dirty = true;
        out.push(LoopEvent::State(RunState::Crashed));
        out.push(LoopEvent::Crashed {
            message: p.message,
            report,
            bundle,
        });
    }

    // ---- time scrub ----------------------------------------------------------------------------------

    fn rewind_to(&mut self, target: u64, out: &mut Vec<LoopEvent>) {
        if matches!(
            self.state,
            RunState::Crashed | RunState::Stopped | RunState::Closing
        ) {
            out.push(LoopEvent::Refused(
                "the world cannot be rewound now".to_owned(),
            ));
            return;
        }
        if target > self.sim.world().clock.tick() {
            out.push(LoopEvent::Refused(
                "cannot scrub forward past the present".to_owned(),
            ));
            return;
        }
        match rewind(&self.factory, &self.ring, &self.log, target) {
            Ok(sim) => {
                self.sim = sim;
                self.game.rewound();
                self.ring.truncate_after(target);
                let keep = self.log.partition_point(|s| s.tick < target);
                self.log.truncate(keep);
                self.logged = self.sim.applied_inputs().len();
                self.shadows.clear();
                self.shadow_span = None;
                self.dirty = true;
                out.push(LoopEvent::Rewound { to: target });
                // Scrubbing pauses: the player decides when to run on from the past.
                self.run_event(RunEvent::Pause, out);
            }
            Err(e) => out.push(LoopEvent::Refused(e.to_string())),
        }
    }

    // ---- the frame -----------------------------------------------------------------------------------

    /// One iteration of the loop at the clock's current time.
    pub fn frame(&mut self) -> Vec<LoopEvent> {
        let mut out = Vec::new();
        let now = self.services.clock.now_monotonic();
        let elapsed = self
            .last_frame
            .map_or(Duration::ZERO, |l| now.saturating_sub(l));
        self.last_frame = Some(now);

        self.poll_saves(&mut out, false);
        self.poll_shadows(&mut out);

        let mut events = Vec::new();
        if let RunState::Running(speed) = self.state {
            let ticks = self.acc.advance(elapsed, speed);
            for _ in 0..ticks {
                if !self.tick(&mut events, &mut out) {
                    break;
                }
            }
            self.dirty |= ticks > 0;
        } else {
            self.acc.reset();
        }

        if self.autosave.poll(now, self.state.is_running()) {
            self.start_save(true);
        }
        if self.state == RunState::Closing {
            self.poll_saves(&mut out, true);
            self.run_event(RunEvent::Finished, &mut out);
        }

        let shown = self.publisher.latest();
        let tick = self.sim.world().clock.tick();
        if self.dirty || !events.is_empty() || self.game.outdated(tick, &shown) {
            let status = LoopStatus {
                run: self.state,
                checkpoint_hash: &self.checkpoint_hash,
                keyframes: self.ring.ticks(),
                keyframe_hash: self
                    .ring
                    .latest()
                    .map_or_else(String::new, |k| k.hash.short()),
            };
            let view = self.game.view(&mut self.sim, status, Some(&shown), &events);
            self.publisher.publish(view);
            self.dirty = false;
        }
        out
    }
}

#[cfg(test)]
mod tests;
