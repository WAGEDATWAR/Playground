//! `replay`: run a recorded log again, compare two logs, and find the tick where they part.

use crate::args::{parse, Parsed, Spec};
use crate::Command;
use ob_kernel::calendar::Calendar;
use ob_kernel::canon::ToCanon;
use ob_kernel::game::{Game, GameContent};
use ob_kernel::hash::StateHash;
use ob_kernel::replay::{bisect, build_sim, diff_logs, replay, ReplayLog};
use ob_kernel::sim::Sim;
use ob_persist::Saves;
use std::process::ExitCode;
use std::sync::Arc;

/// What `replay` needs to know about a game.
pub trait ReplayTool: 'static {
    /// The game's files; they also name the game.
    type Saves: Saves;

    /// The content in these pack folders, or with none named the game's own.
    fn load_content(dirs: &[String]) -> Result<Content<Self>, String>;

    /// When a tick is, in the game's words.
    fn describe_tick(tick: u64) -> String;
}

type G<R> = <<R as ReplayTool>::Saves as Saves>::Game;
/// The loaded content of a game.
pub type Content<R> = Arc<<G<R> as Game>::Content>;
/// A replay log of a game.
pub type Log<R> = ReplayLog<G<R>>;

/// `replay` with `--diff`, `--bisect` and `--rerecord`.
pub fn commands<R: ReplayTool>() -> Vec<Command> {
    vec![Command::new(
        "replay",
        "\
    {tool} replay <log.json> [--content <pack-dir>]... [--snapshot-at <tick>]
        Re-run a replay log and verify every recorded hash (combined and per table). With --snapshot-at,
        also verify that snapshotting at that tick and resuming gives an identical result. Exit 1 on any
        mismatch.
    {tool} replay --diff <a.json> <b.json>
        Compare two logs from their recorded data: first differing input, checkpoint and table.
    {tool} replay --bisect <a.json> <b.json>
        Re-run both logs in lockstep and report the exact tick (and table) where they first differ.
    {tool} replay <log.json> --rerecord [--out <file>]
        Run a log's inputs again and write it with the hashes of this build.
",
        replay_cmd::<R>,
    )]
}

/// The name of the calendar boundary at which the game records its state hash.
fn checkpoint<R: ReplayTool>() -> &'static str {
    <<G<R> as Game>::Calendar as Calendar<G<R>>>::CHECKPOINT.name()
}

/// First 8 hex characters of a hash, for compact display.
fn short(h: &StateHash) -> String {
    h.to_hex().chars().take(8).collect()
}

/// Writes a log: compressed if the name ends as the game's compressed logs do, otherwise as JSON.
pub fn write_log<R: ReplayTool>(path: &str, log: &Log<R>, pretty: bool) -> Result<(), String> {
    if path.ends_with(&format!(".{}", R::Saves::NAMES.log.extension)) {
        return std::fs::write(path, ob_persist::logfile::encode_log::<R::Saves>(log))
            .map_err(|e| format!("cannot write {path}: {e}"));
    }
    let canonical = log.to_canon().to_canonical_string();
    let text = if pretty {
        let v: serde_json::Value = serde_json::from_str(&canonical).map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
    } else {
        canonical
    };
    std::fs::write(path, text + "\n").map_err(|e| format!("cannot write {path}: {e}"))
}

/// Reads a replay log in any form: plain JSON, compressed, or a bug bundle (its trimmed log).
pub fn read_log<R: ReplayTool>(path: &str) -> Result<Log<R>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    ob_persist::logfile::read_any::<R::Saves>(&bytes).map_err(|e| format!("{path}: {e}"))
}

/// Content for a log: from `--content`, else the game's own packs if the log used content.
fn content_for<R: ReplayTool>(log: &Log<R>, p: &Parsed) -> Result<Option<Content<R>>, String> {
    let dirs: Vec<String> = p.all("content").into_iter().map(str::to_owned).collect();
    if !dirs.is_empty() {
        return R::load_content(&dirs).map(Some);
    }
    if log.content.is_empty() {
        return Ok(None);
    }
    R::load_content(&[]).map(Some)
}

/// Splits the run at `at`, snapshots, resumes, and compares with the uninterrupted run.
fn snapshot_equivalence<R: ReplayTool>(
    log: &Log<R>,
    at: u64,
    content: Option<Content<R>>,
) -> Result<bool, String> {
    let mut whole = build_sim(log, content.clone()).map_err(|e| e.to_string())?;
    whole.run_ticks(log.ticks).map_err(|e| e.to_string())?;
    let at = at.min(log.ticks);
    let mut first = build_sim(log, content.clone()).map_err(|e| e.to_string())?;
    first.run_ticks(at).map_err(|e| e.to_string())?;
    let snap = first.snapshot();
    let pending = snap.pending.len();
    let pipeline = <G<R> as Game>::pipeline(&log.profile)
        .ok_or_else(|| format!("unknown profile '{}'", log.profile))?;
    let mut resumed = Sim::restore(snap, pipeline);
    if let Some(c) = content {
        resumed = resumed.with_content(c);
    }
    resumed
        .run_ticks(log.ticks - at)
        .map_err(|e| e.to_string())?;
    let same = resumed.world().state_hash() == whole.world().state_hash();
    println!(
        "snapshot at tick {at} ({pending} input(s) pending): resumed {} uninterrupted ({} vs {})",
        if same { "==" } else { "!=" },
        short(&resumed.world().state_hash()),
        short(&whole.world().state_hash())
    );
    Ok(same)
}

const REPLAY_SPEC: Spec<'static> = Spec {
    values: &["snapshot-at", "content", "out"],
    switches: &["diff", "bisect", "rerecord"],
    optional: &[],
};

fn replay_cmd<R: ReplayTool>(args: &[String]) -> Result<ExitCode, String> {
    let day = checkpoint::<R>();
    let p = parse(args, &REPLAY_SPEC)?;
    if p.has("diff") {
        return diff_cmd::<R>(&p);
    }
    if p.has("bisect") {
        return bisect_cmd::<R>(&p);
    }
    let path = p.positional.first().ok_or("replay needs <log.json>")?;
    let log = read_log::<R>(path)?;
    if p.has("rerecord") {
        return rerecord_cmd::<R>(path, log, &p);
    }
    println!(
        "{path}: world {:?} seed {:?}, {} ticks, {} input(s), {} {day} hash(es), {} content pack(s)",
        log.world_name,
        log.seed_text,
        log.ticks,
        log.inputs.len(),
        log.checkpoints.len(),
        log.content.len()
    );
    let content = content_for::<R>(&log, &p)?;
    let outcome = replay(&log, content.clone()).map_err(|e| e.to_string())?;
    for d in &outcome.checkpoints {
        let bad = outcome
            .mismatches
            .iter()
            .find(|m| m.period == Some(d.period));
        match bad {
            None => println!("  {day} {:>3}  {}  ok", d.period, short(&d.hash)),
            Some(m) => println!(
                "  {day} {:>3}  {}  MISMATCH (tables: {})",
                d.period,
                short(&d.hash),
                m.tables.join(", ")
            ),
        }
    }
    for m in &outcome.mismatches {
        println!(
            "  MISMATCH {:?}: expected {}  actual {}",
            m.period, m.expected, m.actual
        );
    }
    let mut ok = outcome.ok();
    if let Some(at) = p.parse::<u64>("snapshot-at")? {
        ok &= snapshot_equivalence::<R>(&log, at, content)?;
    }
    println!("{}", if ok { "REPLAY OK" } else { "REPLAY FAILED" });
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `replay <log> --rerecord [--out file]`: runs the log's inputs again against the current build and
/// content and writes the result with its new hashes (the golden logs are re-pinned this way after a
/// deliberate change to the state shape or the base content; say why in `docs/DECISIONS.md`).
fn rerecord_cmd<R: ReplayTool>(
    path: &str,
    mut log: Log<R>,
    p: &Parsed,
) -> Result<ExitCode, String> {
    if log.start.is_some() {
        return Err("a trimmed log cannot be re-recorded (it has no start of its own)".into());
    }
    let content = content_for::<R>(&log, p)?;
    if let Some(c) = &content {
        log.content = c.content_refs();
    }
    let mut sim = build_sim(&log, content).map_err(|e| e.to_string())?;
    sim.run_ticks(log.ticks).map_err(|e| e.to_string())?;
    let out = p.one("out").unwrap_or(path);
    write_log::<R>(out, &ReplayLog::record(&sim), false)?;
    println!(
        "re-recorded {} tick(s), {} input(s): final hash {} written to {out}",
        log.ticks,
        log.inputs.len(),
        short(&sim.world().state_hash())
    );
    Ok(ExitCode::SUCCESS)
}

fn two_logs<R: ReplayTool>(p: &Parsed, what: &str) -> Result<(Log<R>, Log<R>), String> {
    match p.positional.as_slice() {
        [a, b] => Ok((read_log::<R>(a)?, read_log::<R>(b)?)),
        _ => Err(format!("replay --{what} needs exactly two log files")),
    }
}

fn diff_cmd<R: ReplayTool>(p: &Parsed) -> Result<ExitCode, String> {
    let day = checkpoint::<R>();
    let (a, b) = two_logs::<R>(p, "diff")?;
    let d = diff_logs(&a, &b);
    if d.identical() {
        println!("the two logs are identical (same header, inputs and hashes)");
        return Ok(ExitCode::SUCCESS);
    }
    for h in &d.header_differences {
        println!("header differs: {h}");
    }
    if let Some(i) = d.first_input_difference {
        println!("first differing input: #{i}");
        println!(
            "  a: {}",
            a.inputs.get(i).map_or("<none>".into(), |s| format!(
                "tick {} {}",
                s.tick,
                s.input.to_canon().to_canonical_string()
            ))
        );
        println!(
            "  b: {}",
            b.inputs.get(i).map_or("<none>".into(), |s| format!(
                "tick {} {}",
                s.tick,
                s.input.to_canon().to_canonical_string()
            ))
        );
    }
    match &d.first_checkpoint_mismatch {
        Some(m) => println!(
            "first differing {day} hash: {day} {} (tick {}) in table(s): {}",
            m.period,
            m.tick,
            m.tables.join(", ")
        ),
        None => println!("all recorded {day} hashes agree"),
    }
    if !d.final_tables.is_empty() {
        println!(
            "final state differs in table(s): {}",
            d.final_tables.join(", ")
        );
    }
    println!("tip: `replay --bisect a.json b.json` finds the exact tick");
    Ok(ExitCode::FAILURE)
}

fn bisect_cmd<R: ReplayTool>(p: &Parsed) -> Result<ExitCode, String> {
    let (a, b) = two_logs::<R>(p, "bisect")?;
    let content = content_for::<R>(&a, p)?.or(content_for::<R>(&b, p)?);
    let r = bisect(&a, &b, content).map_err(|e| e.to_string())?;
    match r.first_diff_tick {
        None => {
            println!(
                "no difference within the first {} ticks",
                a.ticks.min(b.ticks)
            );
            Ok(ExitCode::SUCCESS)
        }
        Some(t) => {
            println!(
                "first difference while processing tick {t} ({}) in table(s): {}",
                R::describe_tick(t),
                r.tables.join(", ")
            );
            for (table, ids) in &r.rows {
                println!("  {table}: differing row(s): {}", ids.join(", "));
            }
            for (label, applied) in [("a", &r.applied_a), ("b", &r.applied_b)] {
                if applied.is_empty() {
                    println!("  {label}: no inputs applied on that tick (the difference comes from earlier state or a system)");
                }
                for s in applied {
                    println!(
                        "  {label}: input {}",
                        s.input.to_canon().to_canonical_string()
                    );
                }
            }
            Ok(ExitCode::FAILURE)
        }
    }
}
