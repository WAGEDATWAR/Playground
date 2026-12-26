//! What the kernel promises every game, checked for one game (ED-017).
//!
//! A game describes a run as a [`Subject`] and calls [`check`] from a test. The suite then runs it in the ways a
//! real session does (again from the same seed, stopped and resumed, saved and loaded, replayed from its log)
//! and compares. A failure almost always means that something the simulation reads is not in the world: a
//! system that keeps state of its own, a field missing from `StateModule::tables`, a clock, a global.
#![forbid(unsafe_code)]

use ob_kernel::canon::{json, Canon, ToCanon};
use ob_kernel::event::Event;
use ob_kernel::game::{check_declaration, Game};
use ob_kernel::input::{SimInput, StampedInput};
use ob_kernel::replay::{bisect, diff_logs, replay, ReplayLog};
use ob_kernel::shadow::{verify_span, Keyframe, ShadowOutcome};
use ob_kernel::sim::{Sim, SimSnapshot};
use ob_kernel::world::World;
use std::sync::Arc;

/// A run of a game, for the suite to repeat. It should make every table change.
pub struct Subject<G: Game> {
    pub seed: String,
    pub content: Option<Arc<G::Content>>,
    /// The inputs of the run, each with the tick it applies on.
    pub inputs: Vec<(u64, SimInput<G>)>,
    /// One more input that changes the world on its tick. The suite looks for the difference it makes. Its tick
    /// is after the first checkpoint of the run and before the end.
    pub extra: (u64, SimInput<G>),
    /// How long the run is: at least two checkpoints of the game's calendar (Playground: two days).
    pub ticks: u64,
    /// The game's tables this run is known not to change. Every other table has to change, or the run would
    /// prove nothing about it.
    pub untouched: &'static [&'static str],
    /// Clears bookkeeping that the game keeps inside a table row but neither saves nor hashes (an edit counter
    /// that keys a cache, say), before two worlds are compared field by field. Most games have none and pass
    /// `|_| {}`.
    pub settle: fn(&mut World<G>),
}

/// A check that failed, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub check: &'static str,
    pub why: String,
}

type Check<G> = fn(&Subject<G>) -> Result<(), String>;

/// The names of the checks, in the order they run.
pub const CHECKS: [&str; 9] = [
    "declaration",
    "coverage",
    "same seed, same run",
    "stopping and resuming",
    "saving and loading",
    "replay",
    "trimmed replay",
    "bisect",
    "shadow verification",
];

/// Runs every check and returns how many there are, or what failed.
pub fn check<G: Game>(s: &Subject<G>) -> Result<usize, Vec<Failure>> {
    let checks: [Check<G>; CHECKS.len()] = [
        declaration,
        coverage,
        same_seed,
        stop_and_resume,
        save_and_load,
        replays,
        trimmed,
        bisects,
        shadow,
    ];
    let failures: Vec<Failure> = CHECKS
        .into_iter()
        .zip(checks)
        .filter_map(|(check, run)| run(s).err().map(|why| Failure { check, why }))
        .collect();
    if failures.is_empty() {
        Ok(CHECKS.len())
    } else {
        Err(failures)
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl<G: Game> Subject<G> {
    /// A sim that continues from `snapshot`, built from nothing but the game's declaration and the content.
    fn resume(&self, snapshot: SimSnapshot<G>) -> Result<Sim<G>, String> {
        let pipeline = G::pipeline(G::PROFILE).ok_or("the recorded profile has no pipeline")?;
        let sim = Sim::restore(snapshot, pipeline);
        Ok(match &self.content {
            Some(c) => sim.with_content(Arc::clone(c)),
            None => sim,
        })
    }

    /// The run with its inputs queued, before its first tick.
    fn start(&self, with_extra: bool) -> Result<Sim<G>, String> {
        let mut sim = self.resume(SimSnapshot {
            world: World::new("Conformance", self.seed.clone()),
            pending: Vec::new(),
            next_seq: 0,
        })?;
        let extra = with_extra.then_some(&self.extra);
        for (tick, input) in self.inputs.iter().chain(extra) {
            sim.submit(*tick, input.clone()).map_err(text)?;
        }
        Ok(sim)
    }

    fn finished(&self, with_extra: bool) -> Result<Sim<G>, String> {
        let mut sim = self.start(with_extra)?;
        sim.run_ticks(self.ticks).map_err(text)?;
        Ok(sim)
    }

    /// Where the run is interrupted: at both ends, around the extra input, and at odd places between.
    fn stops(&self) -> Vec<u64> {
        let (t, x) = (self.ticks, self.extra.0);
        let mut v = vec![0, 1, t / 7, t / 3, t / 2 + 1, x, x + 1, t.saturating_sub(1)];
        v.retain(|s| *s < t);
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Runs to the end, handing the snapshot at every stop through `carry` and going on in a new sim.
    fn interrupted(
        &self,
        carry: impl Fn(SimSnapshot<G>) -> Result<SimSnapshot<G>, String>,
    ) -> Result<Sim<G>, String> {
        let mut sim = self.start(true)?;
        for stop in self.stops() {
            let now = sim.world().clock.tick();
            sim.run_ticks(stop - now).map_err(text)?;
            let snapshot = carry(sim.snapshot()).map_err(|e| format!("at tick {stop}: {e}"))?;
            sim = self.resume(snapshot)?;
        }
        let now = sim.world().clock.tick();
        sim.run_ticks(self.ticks - now).map_err(text)?;
        Ok(sim)
    }
}

/// Which tables differ between two worlds, or nothing if they are the same.
fn same_world<G: Game>(s: &Subject<G>, a: &World<G>, b: &World<G>) -> Result<(), String> {
    let differ: Vec<&str> = a
        .table_hashes()
        .iter()
        .zip(b.table_hashes())
        .filter(|(x, y)| x.1 != y.1)
        .map(|(x, _)| x.0)
        .collect();
    if !differ.is_empty() || a.state_hash() != b.state_hash() {
        return Err(format!("the worlds differ in {}", differ.join(", ")));
    }
    let (mut a, mut b) = (a.clone(), b.clone());
    (s.settle)(&mut a);
    (s.settle)(&mut b);
    if a != b {
        return Err(
            "the worlds hash the same but are not equal: a field is missing from the tables, or \
             derived state was not rebuilt"
                .into(),
        );
    }
    Ok(())
}

fn declaration<G: Game>(s: &Subject<G>) -> Result<(), String> {
    check_declaration::<G>().map_err(text)?;
    let whole = s.finished(false)?;
    match whole.checkpoints() {
        [first, _, ..] if first.tick < s.extra.0 && s.extra.0 < s.ticks => Ok(()),
        _ => {
            Err("the run needs two checkpoints, and the extra input after the first of them".into())
        }
    }
}

fn coverage<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let mut sim = s.start(true)?;
    let mut pending: Vec<(&str, _)> = sim.world().table_hashes();
    let names: Vec<&str> = sim.world().game_tables();
    pending.retain(|(name, _)| names.contains(name));
    for _ in 0..64 {
        sim.run_ticks((s.ticks / 64).max(1)).map_err(text)?;
        let now = sim.world().table_hashes();
        pending.retain(|t| now.contains(t));
    }
    let mut idle: Vec<&str> = pending.into_iter().map(|(name, _)| name).collect();
    let mut expected = s.untouched.to_vec();
    idle.sort_unstable();
    expected.sort_unstable();
    if idle == expected {
        Ok(())
    } else {
        Err(format!(
            "tables that never changed: {idle:?}, expected {expected:?}"
        ))
    }
}

fn same_seed<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let (mut a, mut b) = (s.start(true)?, s.start(true)?);
    for tick in 0..s.ticks {
        let ea: Vec<Event> = a.step().map_err(text)?.events;
        let eb: Vec<Event> = b.step().map_err(text)?.events;
        if ea != eb {
            return Err(format!("the events of tick {tick} differ"));
        }
    }
    if a.checkpoints() != b.checkpoints() {
        return Err("the checkpoints differ".into());
    }
    same_world(s, a.world(), b.world())
}

fn stop_and_resume<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let whole = s.finished(true)?;
    let parts = s.interrupted(|snapshot| {
        let again = s.resume(snapshot.clone())?.snapshot();
        if again == snapshot {
            Ok(again)
        } else {
            Err("a restored sim does not give the same snapshot".into())
        }
    })?;
    same_world(s, whole.world(), parts.world())
}

fn save_and_load<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let reparse = |c: Canon| json::parse(&c.to_canonical_string()).map_err(text);
    let whole = s.finished(true)?;
    let parts = s.interrupted(|snapshot| {
        let world = World::<G>::from_canon(&reparse(snapshot.world.to_canon())?).map_err(text)?;
        same_world(s, &snapshot.world, &world)?;
        let pending = snapshot
            .pending
            .iter()
            .map(|p| StampedInput::from_canon(&reparse(p.to_canon())?).map_err(text))
            .collect::<Result<Vec<_>, String>>()?;
        if pending != snapshot.pending {
            return Err("a queued input changed when it was saved".into());
        }
        Ok(SimSnapshot {
            world,
            pending,
            next_seq: snapshot.next_seq,
        })
    })?;
    same_world(s, whole.world(), parts.world())
}

fn recorded<G: Game>(s: &Subject<G>, with_extra: bool) -> Result<ReplayLog<G>, String> {
    let log = ReplayLog::record(&s.finished(with_extra)?);
    let c = json::parse(&log.to_canon().to_canonical_string()).map_err(text)?;
    let back = ReplayLog::from_canon(&c).map_err(text)?;
    if back == log {
        Ok(back)
    } else {
        Err("the log changed when it was saved".into())
    }
}

fn replay_ok<G: Game>(s: &Subject<G>, log: &ReplayLog<G>) -> Result<(), String> {
    let out = replay(log, s.content.clone()).map_err(text)?;
    if out.ok() {
        Ok(())
    } else {
        Err(format!("the replay differs: {:?}", out.mismatches))
    }
}

fn replays<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let log = recorded(s, true)?;
    replay_ok(s, &log)?;
    // A log that is not true must not pass.
    let mut forged = log.clone();
    forged.inputs.retain(|i| i.input != s.extra.1);
    if replay(&forged, s.content.clone()).map_err(text)?.ok() {
        return Err("a log without the extra input still replays as recorded".into());
    }
    Ok(())
}

fn trimmed<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let log = recorded(s, true)?;
    for at in [s.extra.0, s.ticks / 2] {
        let tail = log.trim(at, s.content.clone()).map_err(text)?;
        replay_ok(s, &tail).map_err(|e| format!("trimmed at tick {at}: {e}"))?;
    }
    Ok(())
}

fn bisects<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let (a, b) = (recorded(s, false)?, recorded(s, true)?);
    if !diff_logs(&a, &a).identical() || diff_logs(&a, &b).identical() {
        return Err("comparing the logs does not tell them apart".into());
    }
    // The same search in the tail of both logs, which start after tick 0.
    let at = a.checkpoints.first().map_or(0, |d| d.tick);
    let tail = |log: &ReplayLog<G>| log.trim(at, s.content.clone()).map_err(text);
    for (what, a, b) in [("whole", &a, &b), ("trimmed", &tail(&a)?, &tail(&b)?)] {
        let found = bisect(a, b, s.content.clone()).map_err(text)?;
        if found.first_diff_tick != Some(s.extra.0) {
            return Err(format!(
                "{what} logs: the extra input applies on tick {}, but bisect says {:?}",
                s.extra.0, found.first_diff_tick
            ));
        }
    }
    Ok(())
}

fn shadow<G: Game>(s: &Subject<G>) -> Result<(), String> {
    let mut sim = s.start(true)?;
    sim.run_ticks(s.extra.0 / 2).map_err(text)?;
    let from = Keyframe::capture(&sim, sim.applied_inputs().len());
    sim.run_ticks(s.ticks - s.extra.0 / 2).map_err(text)?;
    let log = sim.applied_inputs().to_vec();
    let to = Keyframe::capture(&sim, log.len());
    let pipeline = G::pipeline(G::PROFILE).ok_or("the recorded profile has no pipeline")?;
    let restore = |snapshot| {
        let sim = Sim::restore(snapshot, pipeline);
        match &s.content {
            Some(c) => sim.with_content(Arc::clone(c)),
            None => sim,
        }
    };
    match verify_span(restore, &from, &log, &to) {
        ShadowOutcome::Match { .. } => Ok(()),
        other => Err(format!("{other:?}")),
    }
}
