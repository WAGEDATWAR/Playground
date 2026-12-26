//! Developer commands for the simulation driver: `sim`, `time`, `pipeline`.

use crate::args::{parse, parse_size, Parsed, Spec};
use crate::engine_cmds::PlaygroundTool;
use crate::shared::{load_content, short, EventFilter};
use ob_cli::replay::write_log;
use pg_game::containment::validate_containment;
use pg_game::content::ContentSet;
use pg_game::id::{EntityId, Kind};
use pg_game::input::{Command, SettingChange, SimInput};
use pg_game::map::Tile;
use pg_game::pipeline::Pipeline;
use pg_game::replay::ReplayLog;
use pg_game::sim::{Sim, TownSim};
use pg_game::time::{flags_for, DayClock, SlotMinutes, TICKS_PER_DAY};
use pg_game::world::WorldState;
use pg_runtime::exec::ScopedThreads;
use pg_runtime::keyframes::{SimFactory, TownFactory};
use std::process::ExitCode;
use std::sync::Arc;

pub const SIM_SPEC: Spec<'static> = Spec {
    values: &[
        "seed",
        "name",
        "days",
        "ticks",
        "nudge",
        "slot",
        "log",
        "dev-map",
        "dev-pawns",
        "town",
        "residents",
        "water",
        "content",
        "threads",
        "since",
        "until",
        "object",
        "put",
        "propose",
        "day",
        "at",
        "level",
        "filter",
    ],
    switches: &["pretty", "needs"],
    optional: &["events", "console"],
};

/// `<tick>:<number>`.
fn tick_pair(text: &str, flag: &str) -> Result<(u64, i64), String> {
    let (a, b) = text
        .split_once(':')
        .ok_or_else(|| format!("--{flag} expects <tick>:<value>, got '{text}'"))?;
    let tick = a.parse().map_err(|e| format!("--{flag} tick '{a}': {e}"))?;
    let val = b
        .parse()
        .map_err(|e| format!("--{flag} value '{b}': {e}"))?;
    Ok((tick, val))
}

/// `template@x,y`.
fn parse_object(text: &str) -> Result<(String, Tile), String> {
    let (template, at) = text
        .split_once('@')
        .ok_or_else(|| format!("--object expects template@x,y, got '{text}'"))?;
    let (x, y) = crate::args::parse_tile(at)?;
    Ok((template.to_owned(), Tile::new(x, y)))
}

/// `child:owner:container`, for example `obj_2:obj_1:contents`.
fn parse_put(text: &str) -> Result<(EntityId, EntityId, String), String> {
    let parts: Vec<&str> = text.split(':').collect();
    match parts.as_slice() {
        [child, owner, container] => Ok((
            pg_game::id::parse_id(child).map_err(|e| format!("--put child '{child}': {e}"))?,
            pg_game::id::parse_id(owner).map_err(|e| format!("--put owner '{owner}': {e}"))?,
            (*container).to_owned(),
        )),
        _ => Err(format!("--put expects child:owner:container, got '{text}'")),
    }
}

/// Everything `sim` and `map show` need to describe a demo world, as inputs applied at tick 0.
pub struct DemoSetup {
    pub seed: String,
    pub name: String,
    pub map: Option<(i32, i32, u8)>,
    pub pawns: u32,
    /// `--town WxH [--residents N] [--water P]`: a generated town instead of the dev map: `(w, h, water, residents)`.
    pub town: Option<(i32, i32, u32, u32)>,
    pub nudges: Vec<(u64, i64)>,
    pub slots: Vec<(u64, i64)>,
    /// `(template, tile)`: objects spawned on map_1 at tick 1.
    pub objects: Vec<(String, Tile)>,
    /// `(child, owner, container)`: moves applied at tick 2.
    pub puts: Vec<(EntityId, EntityId, String)>,
    /// Commitment proposals: `(tick, proposer, invitee, start slot, slots, place)`.
    pub proposals: Vec<Proposal>,
    pub content: Option<Arc<ContentSet>>,
    pub threads: Option<usize>,
    /// Run the content's script packs too, on the pipeline the game builds (`residents inspect`).
    pub scripts: bool,
}

/// `--propose <tick>:<proposer>:<invitee>:<start>:<len>:<x>,<y>`.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub tick: u64,
    pub proposer: EntityId,
    pub invitee: EntityId,
    pub start: u32,
    pub len: u32,
    pub at: Tile,
}

fn parse_proposal(text: &str) -> Result<Proposal, String> {
    let bad = || format!("--propose expects tick:proposer:invitee:start:len:x,y, got '{text}'");
    let parts: Vec<&str> = text.split(':').collect();
    let [tick, a, b, start, len, at] = parts.as_slice() else {
        return Err(bad());
    };
    let (x, y) = crate::args::parse_tile(at)?;
    Ok(Proposal {
        tick: tick.parse().map_err(|_| bad())?,
        proposer: pg_game::id::parse_id(a).map_err(|e| format!("--propose proposer '{a}': {e}"))?,
        invitee: pg_game::id::parse_id(b).map_err(|e| format!("--propose invitee '{b}': {e}"))?,
        start: start.parse().map_err(|_| bad())?,
        len: len.parse().map_err(|_| bad())?,
        at: Tile::new(x, y),
    })
}

pub fn build_demo(setup: &DemoSetup) -> Result<Sim, String> {
    let world = WorldState::new(setup.name.clone(), setup.seed.clone());
    let mut sim = if setup.scripts {
        SimFactory::dev(setup.content.clone(), 1).new_sim(world)
    } else {
        let sim = Sim::with_dev_systems(world);
        match &setup.content {
            Some(c) => sim.with_content(Arc::clone(c)),
            None => sim,
        }
    };
    if let Some(n) = setup.threads {
        sim.set_executor(Box::new(ScopedThreads::new(n)));
    }
    let cmd = |c: Command| SimInput::Command {
        actor: None,
        cmd: c,
    };
    if let Some((w, h, water, residents)) = setup.town {
        if setup.map.is_some() {
            return Err("use either --town or --dev-map, not both".into());
        }
        sim.submit(
            0,
            cmd(Command::GenerateTown {
                w,
                h,
                water,
                residents,
                tone: "standard".into(),
            }),
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some((w, h, style)) = setup.map {
        sim.submit(0, cmd(Command::DevCreateMap { w, h, style }))
            .map_err(|e| e.to_string())?;
        let map = EntityId::new(Kind::Map, 1);
        for i in 0..setup.pawns {
            sim.submit(
                0,
                cmd(Command::DevSpawnPawn {
                    map,
                    at: None,
                    name: format!("P{}", i + 1),
                }),
            )
            .map_err(|e| e.to_string())?;
        }
    } else if setup.pawns > 0 && setup.town.is_none() {
        return Err("--dev-pawns needs --dev-map (pawns live on a map)".into());
    }
    if setup.map.is_some() || setup.town.is_some() {
        let map = EntityId::new(Kind::Map, 1);
        for (template, at) in &setup.objects {
            sim.submit(
                1,
                cmd(Command::DevSpawnObject {
                    map,
                    at: *at,
                    template: template.clone(),
                }),
            )
            .map_err(|e| e.to_string())?;
        }
        for (child, owner, container) in &setup.puts {
            sim.submit(
                2,
                cmd(Command::DevPutInContainer {
                    child: *child,
                    owner: *owner,
                    container: container.clone(),
                }),
            )
            .map_err(|e| e.to_string())?;
        }
    } else if !setup.objects.is_empty() || !setup.puts.is_empty() {
        return Err("--object and --put need --dev-map".into());
    }
    for pr in &setup.proposals {
        sim.submit(
            pr.tick,
            cmd(Command::DevPropose {
                proposer: pr.proposer,
                invitee: pr.invitee,
                start: pr.start,
                len: pr.len,
                at: pr.at,
                expires_in: u32::try_from(TICKS_PER_DAY).unwrap_or(u32::MAX),
                reschedulable: false,
            }),
        )
        .map_err(|e| e.to_string())?;
    }
    for (tick, amount) in &setup.nudges {
        let amount = i32::try_from(*amount)
            .map_err(|_| format!("--nudge amount {amount} does not fit i32"))?;
        sim.submit(*tick, cmd(Command::DevNudge { amount }))
            .map_err(|e| e.to_string())?;
    }
    for (tick, minutes) in &setup.slots {
        let minutes =
            u32::try_from(*minutes).map_err(|_| format!("--slot minutes {minutes} is invalid"))?;
        sim.submit(
            *tick,
            SimInput::SettingChange(SettingChange::SlotMinutes(minutes)),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(sim)
}

/// Reads the demo-world flags shared by `sim` and `map show`.
pub fn demo_from_flags(p: &Parsed) -> Result<DemoSetup, String> {
    let seed = p.one("seed").ok_or("needs --seed <text>")?.to_owned();
    let map = p
        .one("dev-map")
        .map(|t| parse_size(t).map(|(w, h, s)| (w, h, s.unwrap_or(1))))
        .transpose()?;
    let content_dirs: Vec<String> = p.all("content").into_iter().map(str::to_owned).collect();
    Ok(DemoSetup {
        seed,
        name: p.one("name").unwrap_or("Dev Town").to_owned(),
        map,
        town: p
            .one("town")
            .map(|t| {
                parse_size(t).map(|(w, h, _)| {
                    (
                        w,
                        h,
                        p.parse::<u32>("water").ok().flatten().unwrap_or(18),
                        p.parse::<u32>("residents").ok().flatten().unwrap_or(14),
                    )
                })
            })
            .transpose()?,
        pawns: p.parse::<u32>("dev-pawns")?.unwrap_or(0),
        objects: p
            .all("object")
            .into_iter()
            .map(parse_object)
            .collect::<Result<_, _>>()?,
        puts: p
            .all("put")
            .into_iter()
            .map(parse_put)
            .collect::<Result<_, _>>()?,
        proposals: p
            .all("propose")
            .into_iter()
            .map(parse_proposal)
            .collect::<Result<_, _>>()?,
        nudges: p
            .all("nudge")
            .into_iter()
            .map(|t| tick_pair(t, "nudge"))
            .collect::<Result<_, _>>()?,
        slots: p
            .all("slot")
            .into_iter()
            .map(|t| tick_pair(t, "slot"))
            .collect::<Result<_, _>>()?,
        content: if content_dirs.is_empty() {
            None
        } else {
            Some(load_content(&content_dirs)?)
        },
        threads: p.parse::<usize>("threads")?,
        scripts: false,
    })
}

pub fn sim_cmd(args: &[String]) -> Result<ExitCode, String> {
    let p = parse(args, &SIM_SPEC)?;
    let setup = demo_from_flags(&p)?;
    let (days, ticks) = (p.parse::<u64>("days")?, p.parse::<u64>("ticks")?);
    let total = match (days, ticks) {
        (Some(d), None) => d.checked_mul(TICKS_PER_DAY).ok_or("--days is too large")?,
        (None, Some(t)) => t,
        (None, None) => 3 * TICKS_PER_DAY,
        (Some(_), Some(_)) => return Err("use either --days or --ticks, not both".into()),
    };
    let filter = EventFilter {
        enabled: p.has("events"),
        prefix: p.one("events").map(str::to_owned),
        since: p.parse::<u64>("since")?.unwrap_or(0),
        until: p.parse::<u64>("until")?,
    };

    let mut sim = build_demo(&setup)?;
    println!(
        "world {:?}  seed {:?}  ticks {total} ({} days){}{}",
        setup.name,
        setup.seed,
        total / TICKS_PER_DAY,
        setup.map.map_or(String::new(), |(w, h, s)| format!(
            "  map {w}x{h} style {s}, {} pawn(s)",
            setup.pawns
        )),
        setup
            .threads
            .map_or(String::new(), |n| format!("  path threads {n}")),
    );
    let mut event_count = 0usize;
    // `--console` prints the run the way the in-game developer console shows it (milestone 1.3a): every
    // event at its severity as `[Warn]: text`, from `--level` up (default info), only lines containing
    // `--filter`. `--console debug` or `--level debug` includes the routine detail.
    let console = if p.has("console") {
        let level = p.one("level").or_else(|| p.one("console")).map_or(
            Ok(ob_host::Severity::Info),
            |l| {
                ob_host::Severity::from_id(l).ok_or_else(|| {
                    format!("--level is debug, info, warn, error or fatal, not '{l}'")
                })
            },
        )?;
        Some((level, p.one("filter").unwrap_or("").to_owned()))
    } else {
        None
    };
    let catalog = pg_game::events::catalog();
    for _ in 0..total {
        let report = sim.step().map_err(|e| e.to_string())?;
        event_count += report.events.len();
        if let Some((level, text)) = &console {
            for e in &report.events {
                let (sev, line) = catalog.console_line(e);
                let entry = ob_host::Entry {
                    seq: 0,
                    severity: sev,
                    source: "sim".into(),
                    tick: Some(e.tick),
                    text: line,
                };
                if sev >= *level && ob_host::console::matches_filter(&entry, text) {
                    println!("@{:>7} {}", e.tick, entry.line());
                }
            }
        }
        for e in report
            .events
            .iter()
            .filter(|e| filter.matches(&e.kind, e.tick))
        {
            println!(
                "  event @{:>7}  {:<16} {}",
                e.tick,
                e.kind,
                e.detail.to_canonical_string()
            );
        }
        if let Some(h) = report.checkpoint {
            let tables = sim
                .checkpoints()
                .last()
                .map(|d| {
                    d.tables
                        .iter()
                        .map(|(n, th)| format!("{n}:{}", &short(th)[..4]))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            println!(
                "day {:>3} @tick {:>8}  {}  [{tables}]",
                report.flags.day,
                report.tick,
                short(&h)
            );
        }
    }
    let w = sim.world();
    let walking = w
        .game
        .pawns
        .iter()
        .filter(|(_, p)| p.route.is_some())
        .count();
    println!(
        "done: tick {}  day {}  maps {}  pawns {} ({walking} walking)  objects {}  probe(value={}, minutes={}, days={})  slot={}min  events={event_count}",
        w.clock.tick(),
        w.clock.day(),
        w.game.maps.len(),
        w.game.pawns.len(),
        w.game.objects.len(),
        w.game.probe.value,
        w.game.probe.minutes,
        w.game.probe.days,
        w.game.settings.slot_minutes.get()
    );
    if p.has("needs") {
        print_needs(w);
    }
    let (hits, misses) = sim.path_cache_stats();
    if hits + misses > 0 {
        println!("path cache: {hits} hits, {misses} misses");
    }
    if let Some(c) = sim.content() {
        let report = validate_containment(w, c);
        println!(
            "containment: {}",
            if report.is_ok() {
                "OK".to_owned()
            } else {
                format!("{} violation(s)\n{report}", report.error_count())
            }
        );
    }
    println!("final hash {}", w.state_hash());
    if let Some(path) = p.one("log") {
        write_log::<PlaygroundTool>(path, &ReplayLog::record(&sim), p.has("pretty"))?;
        println!("replay log written to {path}");
    }
    Ok(ExitCode::SUCCESS)
}

/// `pg sim --needs`: each pawn's needs, mood and capacities at the end of the run (Stage 1).
fn print_needs(w: &pg_game::world::WorldState) {
    let Some((_, first)) = w.game.pawns.iter().next() else {
        return;
    };
    let ids: Vec<&String> = first.needs.keys().collect();
    print!(
        "
{:<10} {:<14}",
        "pawn", "mood"
    );
    for n in &ids {
        print!(" {n:>8}");
    }
    println!("  capacities below full");
    for (id, p) in w.game.pawns.iter() {
        print!("{:<10} {:<14}", id.to_string(), p.mood);
        for n in &ids {
            print!(" {:>8}", p.needs.get(*n).copied().unwrap_or(0));
        }
        let low: Vec<String> = p
            .capacities
            .as_pairs()
            .iter()
            .filter(|(_, v)| *v < 1000)
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        println!(
            "  {}",
            if low.is_empty() {
                "-".to_owned()
            } else {
                low.join(", ")
            }
        );
    }
}

fn dev_pipeline() -> Pipeline {
    let mut p = Pipeline::new();
    pg_game::dev::install(&mut p);
    p
}

pub fn time_cmd(args: &[String]) -> Result<ExitCode, String> {
    let p = parse(
        args,
        &Spec {
            values: &["slot-minutes"],
            switches: &[],
            optional: &[],
        },
    )?;
    let tick: u64 = p
        .positional
        .first()
        .ok_or("time needs <tick>")?
        .parse()
        .map_err(|e| format!("tick: {e}"))?;
    let minutes = p
        .parse::<u32>("slot-minutes")?
        .unwrap_or(pg_game::time::DEFAULT_SLOT_MINUTES);
    let slot = SlotMinutes::new(minutes).map_err(|e| e.to_string())?;
    let f = flags_for(tick, slot);
    println!(
        "tick {tick}: day {}  {:02}:{:02}  slot {}/{}  boundaries: minute={} slot={} new_day={}",
        f.day,
        f.minute_of_day / 60,
        f.minute_of_day % 60,
        f.slot_of_day,
        slot.slots_per_day(),
        f.minute,
        f.slot,
        f.new_day
    );
    Ok(ExitCode::SUCCESS)
}

pub fn pipeline_cmd() -> ExitCode {
    println!("{:>2}  {:<24} {:<8} cadence", "#", "system", "kind");
    for (i, (id, kind, cadence)) in dev_pipeline().describe().iter().enumerate() {
        println!("{:>2}  {:<24} {:<8} {}", i + 1, id, kind, cadence);
    }
    ExitCode::SUCCESS
}
