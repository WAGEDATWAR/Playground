//! Replay logs, deterministic replay, and divergence tools (Blueprint §5.3, §18.3, §20).
//!
//! A [`ReplayLog`] records the world's identity (name, seed text, system profile), the content it ran
//! with, the inputs that were applied, and the state hashes (combined and per table) the original run
//! recorded at each checkpoint of the game's calendar. [`replay`] rebuilds the world, feeds the inputs back and checks every hash. Logs are
//! integer-only canonical JSON, so they are the same bytes on every platform.
//!
//! When two runs disagree, [`diff_logs`] says where (first differing checkpoint and tables) from the recorded
//! data alone, and [`bisect`] re-runs both in lockstep to find the first differing *tick*.

use crate::calendar::Calendar;
use crate::canon::{Canon, CanonError, ToCanon};
use crate::game::{Game, GameContent};
use crate::hash::StateHash;
use crate::input::StampedInput;
use crate::sim::{Checkpoint, Sim, SimSnapshot};
use crate::tick::ClockOverflow;
use crate::world::{differing_rows, World};
use std::sync::Arc;

/// A pack a run used, as recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentRefRecord {
    pub pack_id: String,
    pub version: String,
    pub hash: String,
}

/// A [`Checkpoint`], as recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointRecord {
    pub period: u64,
    pub tick: u64,
    pub hash: String,
    /// Per-table hashes (hex), in table order.
    pub tables: Vec<(String, String)>,
}

/// Where a trimmed log starts: the world as saved at `tick` plus the inputs still queued then. A log
/// with a start state replays from there instead of from a fresh world (suggestions S-019, S-001).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartState<G: Game> {
    pub tick: u64,
    pub world: Canon,
    pub pending: Vec<StampedInput<G>>,
    pub next_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayLog<G: Game> {
    pub profile: String,
    pub world_name: String,
    pub seed_text: String,
    pub content: Vec<ContentRefRecord>,
    /// How many ticks the original run simulated.
    pub ticks: u64,
    pub inputs: Vec<StampedInput<G>>,
    pub checkpoints: Vec<CheckpointRecord>,
    pub final_hash: String,
    pub final_tables: Vec<(String, String)>,
    /// Present only in trimmed logs (and bug bundles); the inputs before it are gone.
    pub start: Option<StartState<G>>,
}

fn table_records(tables: &[(&'static str, StateHash)]) -> Vec<(String, String)> {
    tables
        .iter()
        .map(|(n, h)| ((*n).to_owned(), h.to_hex()))
        .collect()
}

impl<G: Game> ReplayLog<G> {
    /// Records a finished run. `sim` must have started from `World::new(world_name, seed_text)`.
    pub fn record(sim: &Sim<G>) -> ReplayLog<G> {
        let w = sim.world();
        ReplayLog {
            profile: G::PROFILE.to_owned(),
            world_name: w.meta.name.clone(),
            seed_text: w.meta.seed_text.clone(),
            content: sim.content().map_or_else(Vec::new, |c| c.content_refs()),
            ticks: w.clock.tick(),
            inputs: sim.applied_inputs().to_vec(),
            checkpoints: sim
                .checkpoints()
                .iter()
                .map(|d| CheckpointRecord {
                    period: d.period,
                    tick: d.tick,
                    hash: d.hash.to_hex(),
                    tables: table_records(&d.tables),
                })
                .collect(),
            final_hash: w.state_hash().to_hex(),
            final_tables: table_records(&w.table_hashes()),
            start: None,
        }
    }

    /// The tick the log's run starts at (0 unless trimmed).
    pub fn start_tick(&self) -> u64 {
        self.start.as_ref().map_or(0, |s| s.tick)
    }

    /// Cuts the log at absolute tick `at`: everything before it is replaced by a snapshot, so the result
    /// replays only the tail but ends at the same hashes. Checkpoints at or before `at` are dropped.
    pub fn trim(
        &self,
        at: u64,
        content: Option<Arc<G::Content>>,
    ) -> Result<ReplayLog<G>, ReplayError> {
        let start = self.start_tick();
        let rel = at
            .checked_sub(start)
            .filter(|r| *r <= self.ticks)
            .ok_or_else(|| {
                ReplayError::BadStart(format!(
                    "tick {at} is outside the log ({start}..={})",
                    start + self.ticks
                ))
            })?;
        let mut sim = build_sim(self, content)?;
        sim.run_ticks(rel)?;
        let snap = sim.snapshot();
        Ok(ReplayLog {
            ticks: self.ticks - rel,
            inputs: Vec::new(),
            checkpoints: self
                .checkpoints
                .iter()
                .filter(|d| d.tick > at)
                .cloned()
                .collect(),
            start: Some(StartState {
                tick: at,
                world: snap.world.to_canon(),
                pending: snap.pending,
                next_seq: snap.next_seq,
            }),
            ..self.clone()
        })
    }
}

/// The game's word for the time between two checkpoints (`day`), which logs are written in.
fn period_key<G: Game>() -> &'static str {
    G::Calendar::CHECKPOINT.name()
}

/// The key of the list of checkpoints in a log (`day_hashes`).
fn checkpoints_key<G: Game>() -> String {
    format!("{}_hashes", period_key::<G>())
}

fn tables_canon(tables: &[(String, String)]) -> Canon {
    Canon::Map(
        tables
            .iter()
            .map(|(n, h)| (n.clone(), Canon::str(h.clone())))
            .collect(),
    )
}

impl<G: Game> ToCanon for ReplayLog<G> {
    fn to_canon(&self) -> Canon {
        let mut log = Canon::map([
            ("format", Canon::str(G::REPLAY_FORMAT)),
            ("version", G::REPLAY_VERSION.to_canon()),
            ("profile", self.profile.to_canon()),
            (
                "world",
                Canon::map([
                    ("name", self.world_name.to_canon()),
                    ("seed_text", self.seed_text.to_canon()),
                ]),
            ),
            (
                "content",
                Canon::List(
                    self.content
                        .iter()
                        .map(|c| {
                            Canon::map([
                                ("pack_id", c.pack_id.to_canon()),
                                ("version", c.version.to_canon()),
                                ("hash", c.hash.to_canon()),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("ticks", self.ticks.to_canon()),
            (
                "inputs",
                Canon::List(self.inputs.iter().map(ToCanon::to_canon).collect()),
            ),
            (
                checkpoints_key::<G>().as_str(),
                Canon::List(
                    self.checkpoints
                        .iter()
                        .map(|d| {
                            Canon::map([
                                (period_key::<G>(), d.period.to_canon()),
                                ("tick", d.tick.to_canon()),
                                ("hash", d.hash.to_canon()),
                                ("tables", tables_canon(&d.tables)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("final_hash", self.final_hash.to_canon()),
            ("final_tables", tables_canon(&self.final_tables)),
        ]);
        // Written only when present, so untrimmed logs keep their exact bytes.
        if let (Some(start), Canon::Map(m)) = (&self.start, &mut log) {
            m.insert(
                "start".to_owned(),
                Canon::map([
                    ("tick", start.tick.to_canon()),
                    ("world", start.world.clone()),
                    (
                        "pending",
                        Canon::List(start.pending.iter().map(ToCanon::to_canon).collect()),
                    ),
                    ("next_seq", start.next_seq.to_canon()),
                ]),
            );
        }
        log
    }
}

fn read_tables(c: &Canon, what: &str) -> Result<Vec<(String, String)>, CanonError> {
    match c {
        Canon::Map(m) => m
            .iter()
            .map(|(k, v)| {
                v.as_str()
                    .map(|s| (k.clone(), s.to_owned()))
                    .ok_or_else(|| CanonError(format!("{what}: table hashes must be text")))
            })
            .collect(),
        _ => Err(CanonError(format!("{what} must be an object"))),
    }
}

impl<G: Game> ReplayLog<G> {
    pub fn from_canon(c: &Canon) -> Result<ReplayLog<G>, CanonError> {
        let text = |v: &Canon, what: &str| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| CanonError(format!("{what} must be text")))
        };
        let num = |v: &Canon, what: &str| {
            v.as_u64()
                .ok_or_else(|| CanonError(format!("{what} must be a non-negative integer")))
        };
        if c.field("format")?.as_str() != Some(G::REPLAY_FORMAT) {
            return Err(CanonError(format!("not a {} log", G::REPLAY_FORMAT)));
        }
        let version = num(c.field("version")?, "version")?;
        if version != u64::from(G::REPLAY_VERSION) {
            return Err(CanonError(format!(
                "unsupported replay version {version} (this build reads {})",
                G::REPLAY_VERSION
            )));
        }
        let world = c.field("world")?;
        let content = c
            .field("content")?
            .as_list()
            .ok_or_else(|| CanonError::new("content must be a list"))?
            .iter()
            .map(|r| {
                Ok(ContentRefRecord {
                    pack_id: text(r.field("pack_id")?, "pack_id")?,
                    version: text(r.field("version")?, "version")?,
                    hash: text(r.field("hash")?, "hash")?,
                })
            })
            .collect::<Result<Vec<_>, CanonError>>()?;
        let inputs = c
            .field("inputs")?
            .as_list()
            .ok_or_else(|| CanonError::new("inputs must be a list"))?
            .iter()
            .map(StampedInput::from_canon)
            .collect::<Result<Vec<_>, _>>()?;
        let (period, key) = (period_key::<G>(), checkpoints_key::<G>());
        let checkpoints = c
            .field(&key)?
            .as_list()
            .ok_or_else(|| CanonError(format!("{key} must be a list")))?
            .iter()
            .map(|d| {
                Ok(CheckpointRecord {
                    period: num(d.field(period)?, period)?,
                    tick: num(d.field("tick")?, "tick")?,
                    hash: text(d.field("hash")?, "hash")?,
                    tables: read_tables(d.field("tables")?, "tables")?,
                })
            })
            .collect::<Result<Vec<_>, CanonError>>()?;
        Ok(ReplayLog {
            profile: text(c.field("profile")?, "profile")?,
            world_name: text(world.field("name")?, "world name")?,
            seed_text: text(world.field("seed_text")?, "seed text")?,
            content,
            ticks: num(c.field("ticks")?, "ticks")?,
            inputs,
            checkpoints,
            final_hash: text(c.field("final_hash")?, "final_hash")?,
            final_tables: read_tables(c.field("final_tables")?, "final_tables")?,
            start: match c.get("start") {
                None | Some(Canon::Null) => None,
                Some(s) => Some(StartState {
                    tick: num(s.field("tick")?, "start.tick")?,
                    world: s.field("world")?.clone(),
                    pending: s
                        .field("pending")?
                        .as_list()
                        .ok_or_else(|| CanonError::new("start.pending must be a list"))?
                        .iter()
                        .map(StampedInput::from_canon)
                        .collect::<Result<Vec<_>, _>>()?,
                    next_seq: num(s.field("next_seq")?, "start.next_seq")?,
                }),
            },
        })
    }
}

/// A hash that did not match the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The number of the period whose checkpoint it was; `None` for the final hash.
    pub period: Option<u64>,
    pub expected: String,
    pub actual: String,
    /// The tables whose hashes differ (when per-table hashes were recorded).
    pub tables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayOutcome {
    pub checkpoints: Vec<Checkpoint>,
    pub final_hash: StateHash,
    pub mismatches: Vec<Mismatch>,
}

impl ReplayOutcome {
    pub fn ok(&self) -> bool {
        self.mismatches.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    UnknownProfile(String),
    BadInput(String),
    /// The log used content but none was supplied.
    MissingContent,
    /// The supplied content is not the content the log was recorded with.
    ContentMismatch(String),
    /// The log's start state could not be restored, or a trim point is out of range.
    BadStart(String),
    Clock,
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplayError::UnknownProfile(p) => write!(f, "unknown system profile '{p}'"),
            ReplayError::BadInput(m) => write!(f, "log input rejected: {m}"),
            ReplayError::MissingContent => {
                f.write_str("the log was recorded with content packs, but none were supplied")
            }
            ReplayError::ContentMismatch(m) => write!(f, "content differs from the recording: {m}"),
            ReplayError::BadStart(m) => write!(f, "bad start state: {m}"),
            ReplayError::Clock => f.write_str("simulation clock overflowed"),
        }
    }
}

impl std::error::Error for ReplayError {}

impl From<ClockOverflow> for ReplayError {
    fn from(_: ClockOverflow) -> Self {
        ReplayError::Clock
    }
}

fn check_content<G: Game>(
    log: &ReplayLog<G>,
    content: Option<&G::Content>,
) -> Result<(), ReplayError> {
    if log.content.is_empty() {
        return Ok(());
    }
    let content = content.ok_or(ReplayError::MissingContent)?;
    let have = content.content_refs();
    if have == log.content {
        return Ok(());
    }
    let mut diffs = Vec::new();
    for want in &log.content {
        match have.iter().find(|h| h.pack_id == want.pack_id) {
            None => diffs.push(format!("pack '{}' is missing", want.pack_id)),
            Some(h) if h.hash != want.hash => diffs.push(format!(
                "pack '{}' changed (recorded {} {}, have {} {})",
                want.pack_id,
                want.version,
                want.hash.chars().take(8).collect::<String>(),
                h.version,
                h.hash.chars().take(8).collect::<String>()
            )),
            Some(_) => {}
        }
    }
    for h in &have {
        if !log.content.iter().any(|w| w.pack_id == h.pack_id) {
            diffs.push(format!("pack '{}' was not in the recording", h.pack_id));
        }
    }
    Err(ReplayError::ContentMismatch(diffs.join("; ")))
}

/// Builds the sim a log was recorded from, with every input queued.
pub fn build_sim<G: Game>(
    log: &ReplayLog<G>,
    content: Option<Arc<G::Content>>,
) -> Result<Sim<G>, ReplayError> {
    let pipeline = G::pipeline(&log.profile)
        .ok_or_else(|| ReplayError::UnknownProfile(log.profile.clone()))?;
    check_content(log, content.as_deref())?;
    let mut sim = match &log.start {
        None => Sim::new(
            World::new(log.world_name.clone(), log.seed_text.clone()),
            pipeline,
        ),
        Some(start) => Sim::restore(
            SimSnapshot {
                world: World::from_canon(&start.world)
                    .map_err(|e| ReplayError::BadStart(e.to_string()))?,
                pending: start.pending.clone(),
                next_seq: start.next_seq,
            },
            pipeline,
        ),
    };
    if let Some(c) = content {
        sim = sim.with_content(c);
    }
    // Inputs are logged in application order, so resubmitting in that order preserves tie-breaks.
    for stamped in &log.inputs {
        sim.submit(stamped.tick, stamped.input.clone())
            .map_err(|e| ReplayError::BadInput(e.to_string()))?;
    }
    Ok(sim)
}

fn differing_tables(a: &[(String, String)], b: &[(&'static str, StateHash)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, hex) in a {
        match b.iter().find(|(n, _)| n == name) {
            Some((_, h)) if &h.to_hex() == hex => {}
            _ => out.push(name.clone()),
        }
    }
    out
}

/// Re-runs a log and compares every recorded hash.
pub fn replay<G: Game>(
    log: &ReplayLog<G>,
    content: Option<Arc<G::Content>>,
) -> Result<ReplayOutcome, ReplayError> {
    let mut sim = build_sim(log, content)?;
    sim.run_ticks(log.ticks)?;

    let final_hash = sim.world().state_hash();
    let mut mismatches = Vec::new();
    let produced = sim.checkpoints();
    for (i, expected) in log.checkpoints.iter().enumerate() {
        match produced.get(i) {
            Some(d)
                if d.period == expected.period
                    && d.tick == expected.tick
                    && d.hash.to_hex() == expected.hash => {}
            Some(d) => mismatches.push(Mismatch {
                period: Some(expected.period),
                expected: expected.hash.clone(),
                actual: d.hash.to_hex(),
                tables: differing_tables(&expected.tables, &d.tables),
            }),
            None => mismatches.push(Mismatch {
                period: Some(expected.period),
                expected: expected.hash.clone(),
                actual: "<missing>".into(),
                tables: Vec::new(),
            }),
        }
    }
    if produced.len() > log.checkpoints.len() {
        mismatches.push(Mismatch {
            period: produced.get(log.checkpoints.len()).map(|d| d.period),
            expected: format!("<no more {} hashes>", period_key::<G>()),
            actual: format!("<extra {} hash>", period_key::<G>()),
            tables: Vec::new(),
        });
    }
    if final_hash.to_hex() != log.final_hash {
        mismatches.push(Mismatch {
            period: None,
            expected: log.final_hash.clone(),
            actual: final_hash.to_hex(),
            tables: differing_tables(&log.final_tables, &sim.world().table_hashes()),
        });
    }
    Ok(ReplayOutcome {
        checkpoints: produced.to_vec(),
        final_hash,
        mismatches,
    })
}

/// Where two logs first disagree, worked out from the recorded data alone (no re-running).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogDiff {
    pub header_differences: Vec<String>,
    /// Index of the first input that differs (or where one list ends early).
    pub first_input_difference: Option<usize>,
    /// The first checkpoint whose hash differs, with the tables that differ.
    pub first_checkpoint_mismatch: Option<CheckpointMismatch>,
    /// Tables whose final hashes differ.
    pub final_tables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointMismatch {
    pub period: u64,
    pub tick: u64,
    pub tables: Vec<String>,
}

impl LogDiff {
    pub fn identical(&self) -> bool {
        self.header_differences.is_empty()
            && self.first_input_difference.is_none()
            && self.first_checkpoint_mismatch.is_none()
            && self.final_tables.is_empty()
    }
}

fn tables_that_differ(a: &[(String, String)], b: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, hex) in a {
        if b.iter().find(|(n, _)| n == name).map(|(_, h)| h) != Some(hex) {
            out.push(name.clone());
        }
    }
    for (name, _) in b {
        if !a.iter().any(|(n, _)| n == name) {
            out.push(name.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn diff_logs<G: Game>(a: &ReplayLog<G>, b: &ReplayLog<G>) -> LogDiff {
    let mut header = Vec::new();
    if a.profile != b.profile {
        header.push(format!("profile: {} vs {}", a.profile, b.profile));
    }
    if a.world_name != b.world_name {
        header.push(format!(
            "world name: {:?} vs {:?}",
            a.world_name, b.world_name
        ));
    }
    if a.seed_text != b.seed_text {
        header.push(format!("seed: {:?} vs {:?}", a.seed_text, b.seed_text));
    }
    if a.ticks != b.ticks {
        header.push(format!("ticks: {} vs {}", a.ticks, b.ticks));
    }
    if a.content != b.content {
        header.push("content packs or their hashes differ".to_owned());
    }
    let first_input_difference =
        (0..a.inputs.len().max(b.inputs.len())).find(|&i| a.inputs.get(i) != b.inputs.get(i));
    let first_checkpoint_mismatch = a
        .checkpoints
        .iter()
        .zip(&b.checkpoints)
        .find(|(x, y)| x.hash != y.hash)
        .map(|(x, y)| CheckpointMismatch {
            period: x.period,
            tick: x.tick,
            tables: tables_that_differ(&x.tables, &y.tables),
        });
    LogDiff {
        header_differences: header,
        first_input_difference,
        first_checkpoint_mismatch,
        final_tables: tables_that_differ(&a.final_tables, &b.final_tables),
    }
}

/// The result of running two logs in lockstep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BisectResult<G: Game> {
    /// The tick whose step first made the two worlds differ (the clock value *before* that step), or
    /// `None` if they never differ within the shorter run.
    pub first_diff_tick: Option<u64>,
    pub tables: Vec<String>,
    /// For each differing entity table, the entities (ids) whose rows differ (S-023).
    pub rows: Vec<(String, Vec<String>)>,
    /// The inputs each run applied on that tick.
    pub applied_a: Vec<StampedInput<G>>,
    pub applied_b: Vec<StampedInput<G>>,
}

/// The tick of the last checkpoint before the first one that differs. The start of the logs when their first
/// checkpoint differs already, when none differs, or when they do not start together.
fn last_agreed_tick<G: Game>(a: &ReplayLog<G>, b: &ReplayLog<G>) -> u64 {
    let start = a.start_tick();
    let differs = a
        .checkpoints
        .iter()
        .zip(&b.checkpoints)
        .position(|(x, y)| x.hash != y.hash);
    differs
        .filter(|_| start == b.start_tick())
        .and_then(|i| a.checkpoints.get(i.checked_sub(1)?))
        .map_or(start, |d| d.tick)
}

/// Runs both logs tick by tick and reports the first tick at which their per-table hashes differ.
/// To avoid hashing every tick, both runs fast-forward to the last checkpoint where the recorded hashes still
/// agreed before comparing.
pub fn bisect<G: Game>(
    a: &ReplayLog<G>,
    b: &ReplayLog<G>,
    content: Option<Arc<G::Content>>,
) -> Result<BisectResult<G>, ReplayError> {
    let mut sa = build_sim(a, content.clone())?;
    let mut sb = build_sim(b, content)?;
    let limit = a.ticks.min(b.ticks);
    let start = last_agreed_tick(a, b)
        .saturating_sub(a.start_tick())
        .min(limit);
    sa.run_ticks(start)?;
    sb.run_ticks(start)?;
    for _ in start..limit {
        let (before_a, before_b) = (sa.applied_inputs().len(), sb.applied_inputs().len());
        let tick = sa.world().clock.tick();
        sa.step()?;
        sb.step()?;
        let (ha, hb) = (sa.world().table_hashes(), sb.world().table_hashes());
        if ha != hb {
            let tables = ha
                .iter()
                .zip(&hb)
                .filter(|(x, y)| x.1 != y.1)
                .map(|(x, _)| x.0.to_owned())
                .collect();
            let rows: Vec<(String, Vec<String>)> = {
                let names: &Vec<String> = &tables;
                names
                    .iter()
                    .map(|t| (t.clone(), differing_rows(sa.world(), sb.world(), t)))
                    .filter(|(_, r)| !r.is_empty())
                    .collect()
            };
            return Ok(BisectResult {
                first_diff_tick: Some(tick),
                tables,
                rows,
                applied_a: sa.applied_inputs().get(before_a..).unwrap_or(&[]).to_vec(),
                applied_b: sb.applied_inputs().get(before_b..).unwrap_or(&[]).to_vec(),
            });
        }
    }
    Ok(BisectResult {
        first_diff_tick: None,
        tables: Vec::new(),
        rows: Vec::new(),
        applied_a: Vec::new(),
        applied_b: Vec::new(),
    })
}

#[cfg(test)]
mod tests;
