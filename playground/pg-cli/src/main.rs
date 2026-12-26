//! `pg`: headless developer tooling (Blueprint §20). Developer-only; never part of the shipped game.
//!
//! It is Oberon's developer tool (`ob-cli`) with Playground plugged in: the commands every game has come from the
//! engine, set up in [`engine_cmds`], and the ones about towns, residents and Playground's own checks are here.

use ob_cli::{Command, Tool};
use std::process::ExitCode;

mod args;
mod bench_cmds;
mod check_cmds;
mod dialogue_cmds;
mod digest_cmds;
mod engine_cmds;
mod map_cmds;
mod milestone_cmds;
mod pack_cmds;
mod persist_cmds;
mod pins_cmds;
mod preview_cmds;
mod residents_cmds;
mod runtime_cmds;
mod sched_cmds;
mod schema_cmds;
mod settings_cmds;
mod shared;
mod sim_cmds;
mod worldgen_cmds;

fn main() -> ExitCode {
    Tool::new("pg", "Playground developer tool", env!("CARGO_PKG_VERSION"))
        .with(engine_cmds::commands())
        .with(commands())
        .main()
}

/// What only Playground has.
fn commands() -> Vec<Command> {
    vec![
        Command::new(
            "ai dialogue-test",
            "\
    {tool} ai dialogue-test [--seed S] [--tone T] [--filter off] [--reply TEXT]
        Show what the AI would be sent for a town's first conversation and the lines the game uses without it.
",
            dialogue_cmds::dialogue_test,
        ),
        Command::new(
            "sim",
            "\
    {tool} sim --seed <text> [--console [LEVEL]] [--level L] [--filter TEXT] [--needs] [--days <n> | --ticks <n>] [--name <text>] [--dev-map WxH[:style]]
           [--dev-pawns <n>] [--content <pack-dir>]... [--threads <n>] [--nudge <tick>:<amount>]...
           [--object <template>@x,y]... [--put <child>:<owner>:<container>]...
           [--propose <tick>:<proposer>:<invitee>:<start>:<len>:<x>,<y>]...
           [--slot <tick>:<minutes>]... [--events [kind-prefix]] [--since <tick>] [--until <tick>]
           [--log <file>] [--pretty]
        Run the dev simulation headless; print the state hash at every day boundary (with per-table
        hashes) and optionally write a replay log. --dev-map creates a generated town (style 1) or open
        grass (style 0) with --dev-pawns wandering pawns. --events prints events, filtered by kind prefix
        and tick range.
",
            sim_cmds::sim_cmd,
        ),
        Command::new(
            "time",
            "\
    {tool} time <tick> [--slot-minutes <m>]    Show day / clock time / slot / boundary flags for a tick.
",
            sim_cmds::time_cmd,
        ),
        Command::new(
            "pipeline",
            "\
    {tool} pipeline               Show the tick pipeline: systems in execution order and their cadence.
",
            |_| Ok(sim_cmds::pipeline_cmd()),
        ),
        Command::new(
            "map",
            "\
    {tool} map show [--seed <text>] [--dev-map WxH[:style]] [--dev-pawns <n>] [--ticks <n>] [--no-routes]
        Draw a demo map after N ticks: terrain, objects, pawns and their routes, plus a pawn table.
    {tool} map path --from x,y --to x,y [--size WxH[:style]] [--seed <text>] [--cap <n>]
        Run one path request on a demo map and draw the route.
    {tool} map bench-paths [--size WxH[:style]] [--requests <n>] [--threads 1,2,4,8] [--seed <text>]
        Solve the same batch of requests serially and on several thread counts; verifies identical results.
",
            map_cmds::map_cmd,
        ),
        Command::new(
            "schedule",
            "\
    {tool} schedule explain <pawn> --seed <text> --dev-map WxH --dev-pawns <n> [--day <n>] [--at <tick>]
                           [--propose ...]... [other sim flags]
        Run the dev simulation to a tick (default: just after the day's first slot boundary) and print
        the pawn's day: every reservation with its priority and the plain-sentence reason it is there,
        open time, what could not be placed and why, and the pawn's commitments.
",
            sched_cmds::schedule_cmd,
        ),
        Command::new(
            "actions",
            "\
    {tool} actions                List the closed action registry: ids, parameters, steps.
",
            |_| Ok(sched_cmds::actions_cmd()),
        ),
        Command::new(
            "residents",
            "\
    {tool} residents generate [--seed S] [--count N] [--content dir]...
    {tool} residents report --seed S --town WxH [--residents N] [--days N] [--dot FILE] [--content dir]...
        How a town's social life went: conversations per day and topics, loneliness, moods, labels, the
        strongest and weakest pairs and the friendship graph.
    {tool} residents inspect <pawn> --seed S --town WxH [--residents N] [--days N] [--topic T] [--with PAWN] [--content dir]...
                                          The people a seed produces: households, occupations, starting
                                          relationships and shared memories.
",
            residents_cmds::residents_cmd,
        ),
        Command::new(
            "worldgen",
            "\
    {tool} worldgen preview [--seed S] [--size WxH] [--water PERCENT] [--residents N] [--tone T] [--no-map] [--expect HASH]
                                          Generate a town and draw it: districts, roads, buildings, plazas, homes.
",
            worldgen_cmds::worldgen_cmd,
        ),
        Command::new(
            "save",
            "\
    {tool} save create <dir> [--world <id>] --seed <text> [--days <n> | --ticks <n>] [sim flags]
        Run the dev simulation and save it as a world slot (two generations, atomic writes).
    {tool} save list <dir>                      List the worlds in a save directory.
    {tool} save inspect <dir> <world>           Manifest, generations, file headers.
    {tool} save verify <dir> <world> [--content <pack-dir>]...
        Check every generation (checksum, decode, hash, containment) and the load path. Exit 1 if the
        newest generation is not clean.
    {tool} save load <dir> <world> [--ticks <n>] [--content <pack-dir>]...
        Load a world (recovering from damage if needed) and optionally keep running it.
    {tool} save export <dir> <world> --out <file>     Write a portable export.
    {tool} save import <dir> <file> --world <new-id> [--overwrite]   Validate an export and write it as a new slot.
",
            persist_cmds::save_cmd,
        ),
        Command::new(
            "bugbundle",
            "\
    {tool} bugbundle create <log> --at <tick> --out <file.pgbundle> [--note <text>]
        Cut a replay log at a tick: a snapshot plus the tail, small enough to attach to a bug report.
    {tool} bugbundle run <file.pgbundle>        Replay a bundle and verify its hashes.
",
            persist_cmds::bugbundle_cmd,
        ),
        Command::new(
            "scenario",
            "\
    {tool} scenario run <file.json>...          Run scenario files (build, run, save, reload, damage, recover, assert).
",
            persist_cmds::scenario_cmd,
        ),
        Command::new(
            "pack",
            "\
    {tool} pack lint <dir> [--base dir] [--with dir]...
        Load a pack with the base pack, lint its scripts (API names, capabilities, order-sensitive
        iteration, module-level state) and start it in the script host.
    {tool} pack test <dir> [--days N] [--pawns N] [--update] [--with dir]...
        Run the pack headless under golden hashes (packs/golden/<id>.json), then again rebuilding every VM at
        each day boundary; both must agree. A pack that registers actions runs in a small generated town.
    {tool} pack docs [--luau]     The generated API reference, or pg.d.luau for editors.
    {tool} pack new <id> <dir>    Scaffold a pack.
",
            pack_cmds::pack_cmd,
        ),
        Command::new(
            "run",
            "\
    {tool} run [--dir D] [--world id] [--seed s --dev-map WxH --dev-pawns N] [--seconds S]
           [--speed 1x|3x|9x|27x] [--shadow N] [--autosave-minutes M] [--scrub TICK] [--content dir]
        Run a world on the simulation thread in real time with autosave, optional shadow
        verification and a final save; creates the slot if absent, loads it if present.
",
            runtime_cmds::run_cmd,
        ),
        Command::new(
            "profile",
            "\
    {tool} profile [--dev-map WxH] [--dev-pawns N] [--days D | --ticks N] [--threads N]
               [--town WxH [--residents N] [--water P] [--content dir]]
        Time every system over a headless run (default 200 dev pawns, one day); prints the table. With --town the
        run is a generated town with its real systems (needs, schedules, conversations, memories).
",
            runtime_cmds::profile_cmd,
        ),
        Command::new(
            "settings",
            "\
    {tool} settings list | get <id> | set <id> <value> | reset <id> [--dir D]
                                            The device settings registry: typed, ranged, validated (default dir ./pg-data).
",
            settings_cmds::settings_cmd,
        ),
        Command::new(
            "tools",
            "\
    {tool} tools                  The developer-tool registry (command-line and overlay tools).
",
            |_| Ok(runtime_cmds::tools_cmd()),
        ),
        Command::new(
            "check",
            "\
    {tool} check [--verbose]                    Run the developer checks (vectors, content, golden replay, scenarios,
                                            saves, bundles, redaction) and print one PASS/FAIL report.
",
            check_cmds::check_cmd,
        ),
        Command::new(
            "pins",
            "\
    {tool} pins list|check|update [--full] [--only TEXT]
        Every pinned hash (golden replay, pack goldens, scenario hashes, town starting hash, fixtures):
        list them, compare them all, or re-record them all and show where the golden replay changed.
",
            pins_cmds::pins_cmd,
        ),
        Command::new(
            "schema",
            "\
    {tool} schema check|update|show
        The shape of a saved world (every field path and the kinds seen there) against golden/schema-shape.txt;
        fails when a save changes without a schema bump or migration.
",
            schema_cmds::schema_cmd,
        ),
        Command::new(
            "bench",
            "\
    {tool} bench --list | --all | --targets a,b [--runs N] [--out DIR] [--baseline FILE.json]
        Time the named targets (tick loop, towns, world generation, paths, replay) and write a report file
        (JSON and Markdown) under bench/reports/. Run in release mode.
",
            bench_cmds::bench_cmd,
        ),
        Command::new(
            "preview",
            "\
    {tool} preview
        Builds the game in release mode and saves it as preview/Playground-preview_<buildstring>.exe (the commit hash,
        plus -dirty and a time stamp when there are uncommitted changes); keeps the newest 8.
",
            preview_cmds::preview_cmd,
        ),
        Command::new(
            "milestone",
            "\
    {tool} milestone [--skip-tests] [--tag NAME] [--no-preview]
        The whole milestone checklist: format, dependency rule, clippy, tests, check --full, app smoke test;
        prints a status report and optionally tags the commit. Commits and pushes nothing.
",
            milestone_cmds::milestone_cmd,
        ),
    ]
}
