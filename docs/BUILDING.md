# Building and testing Playground

This is everything you need to build the project, run the full test suite, and try the developer tools on your own machine. Playground is a Rust workspace; you can build and run the **game** (`pg-app`, pre-alpha), the **test suite** and the **`pg` developer tool**.

## 1. One-time setup (Windows)

1. **Git.** You already have it (Git for Windows).
2. **Rust.** Install from <https://rustup.rs> (accept the defaults). The repository pins the exact compiler in `rust-toolchain.toml` (currently 1.99.0); the first `cargo` command inside the repo downloads that version automatically.
3. **Visual Studio Build Tools** with the **"Desktop development with C++"** workload (needed by Rust on Windows for the linker). If `cargo build` later says `link.exe not found`, this is the missing piece.
4. **Python 3** (3.11 or newer, on your `PATH`). Used only by the small scripts in `scripts/`, such as `check_deps.py` and `check_deferrals.py`.
5. *Optional:* `cargo install cargo-deny --locked` if you want to run the license and advisory check locally (CI always runs it, but only warns about yanked crates; the local check fails on them).

Open a **new** terminal after installing so the new `PATH` is picked up. Check it worked:

```bash
cargo --version
python --version
```

## 2. Get the code

```bash
git clone https://github.com/WAGEDATWAR/Playground.git
cd Playground
```

To build an exact milestone, check out its tag (tags are `m0.0`, `m0.1`, …):

```bash
git checkout m0.7
```

Go back to the latest work with `git checkout main`.

## 3. Run the tests

```bash
cargo test --workspace
```

The first run compiles everything (a few minutes); later runs are fast. You should see `test result: ok.` lines and no `FAILED`. As of 2026-12-25 that is 1,083 tests. `cargo run -p pg-cli -- check` runs every developer check in one go. To run only one crate or a few tests:

```bash
cargo test -p pg-game                  # just the simulation core
cargo test -p pg-game movement         # only tests with "movement" in their name
cargo test -p pg-game --test base_pack
```

The same checks CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
python scripts/check_deps.py           # which crate may depend on which; release overflow checks stay on
python scripts/check_deferrals.py      # docs/DEFERRALS.md and the DEFERRED markers in the code agree
python scripts/check_engine_alone.py   # the engine builds and passes its tests without the game (a minute or two)
cargo deny check                       # optional (needs cargo-deny)
```

## 4. Build and run the developer tool (`pg`)

```bash
cargo build --release -p pg-cli        # produces target\release\pg.exe
cargo run -p pg-cli -- <command>       # build (if needed) and run in one step
```

`cargo run` builds a slower debug binary; add `--release` for speed (it matters for `pg map bench-paths` and long simulations). Everything after `--` is passed to `pg`. Run `cargo run -q -p pg-cli -- help` for the full command list. A good tour:

```bash
# Determinism self-test: published and pinned test vectors (must say "0 failed")
cargo run -q -p pg-cli -- selftest

# Look at the shipped content and how a template resolves through its inheritance chain
cargo run -q -p pg-cli -- content lint
cargo run -q -p pg-cli -- content resolve furniture.drawer

# Draw a generated town with walking pawns
cargo run -q -p pg-cli -- map show --seed playground --dev-map 56x30 --dev-pawns 6 --ticks 400 --content data/base

# Pathfinding: one request drawn, then serial vs threaded (results must be identical)
cargo run -q --release -p pg-cli -- map path --from 2,2 --to 37,12 --size 40x14
cargo run -q --release -p pg-cli -- map bench-paths --threads 1,2,4,8

# Simulate three days and write a replay log, then verify it (and a mid-run snapshot)
cargo run -q -p pg-cli -- sim --seed demo --dev-map 40x30 --dev-pawns 8 --days 3 --log demo.json
cargo run -q -p pg-cli -- replay demo.json --snapshot-at 12345

# A pawn's planned day, with the reason for every slot (add --propose to arrange a meeting)
cargo run -q -p pg-cli -- schedule explain pawn_1 --seed town --dev-map 48x36 --dev-pawns 4 --propose 400:pawn_1:pawn_2:20:2:10,10 --at 9000
# The closed action registry
cargo run -q -p pg-cli -- actions
# Watch tasks and commitments happen
cargo run -q -p pg-cli -- sim --seed town --dev-map 48x36 --dev-pawns 4 --days 1 --events task

# Saves: create a world slot, inspect and verify it, damage it on purpose, watch it recover
cargo run -q -p pg-cli -- save create saves --world town --seed demo --dev-map 40x30 --dev-pawns 6 --days 2 --content data/base
cargo run -q -p pg-cli -- save create saves --world town --seed demo --dev-map 40x30 --dev-pawns 6 --days 3 --content data/base
cargo run -q -p pg-cli -- save inspect saves town
cargo run -q -p pg-cli -- save verify saves town --content data/base
#   (now flip a byte in saves/worlds/town/state.2.pgsave with any hex editor and run verify and load again)
cargo run -q -p pg-cli -- save load saves town --ticks 1000
# Export a world to a portable file and import it as a new slot
cargo run -q -p pg-cli -- save export saves town --out town.export.json
cargo run -q -p pg-cli -- save import saves town.export.json --world town-copy
# Bug bundles: cut a replay log at a tick; the bundle replays on any machine
cargo run -q -p pg-cli -- bugbundle create golden/dev-town-3days.json --at 20000 --note "demo" --out demo.pgbundle
cargo run -q -p pg-cli -- bugbundle run demo.pgbundle
# Scenarios: executable acceptance checks
cargo run -q -p pg-cli -- scenario run scenarios/persistence.json
# What changed between two content sets
cargo run -q -p pg-cli -- content diff data/base data/base

# One command that runs the developer checks and prints a single report (run from the repository root)
cargo run -q -p pg-cli -- check
# AI client skeleton (no network needed): providers, the exact request that would be sent, the leak check
cargo run -q -p pg-cli -- ai providers
cargo run -q -p pg-cli -- ai test --provider anthropic --dry-run
cargo run -q -p pg-cli -- ai test --provider player2 --dry-run
cargo run -q -p pg-cli -- ai selfcheck
# With your own key (kept in the OS credential store, never in files): set it from an environment variable,
# then run the real connection test
#   PowerShell:  $env:MY_KEY = "sk-..."; cargo run -q -p pg-cli -- ai key set openai --from-env MY_KEY
cargo run -q -p pg-cli -- ai test --provider openai
# Player2 signs in with a code instead of a pasted key (the registered client id is built in):
#   cargo run -q -p pg-cli -- ai login player2
cargo run -q -p pg-cli -- ai test --provider player2

# The golden replay CI checks on every OS
cargo run -q -p pg-cli -- replay golden/dev-town-3days.json --snapshot-at 12345
```

If you change something and a replay no longer matches, `pg replay --diff a.json b.json` and `pg replay --bisect a.json b.json` tell you where (table, then exact tick) the two runs part ways.

## 5. Where things are

| Path | What |
| --- | --- |
| `playground/pg-game` | The deterministic simulation core |
| `oberon/ob-content` | Templates, components, content packs, settings and strings (Oberon) |
| `oberon/ob-host`, `oberon/ob-host-os` | Storage, secrets, network and clock, and their desktop versions (Oberon) |
| `oberon/ob-ai` | AI providers and the client (Oberon) |
| `oberon/ob-canon` | Canonical values and the strict JSON parser (Oberon) |
| `oberon/ob-kernel` | The world, the tick, calendars, commands, replay, hashing, ids, tables, RNG, numerics, reader, test vectors (Oberon kernel; D-092) |
| `oberon/ob-sample` | A small game that uses only the engine: `cargo run -p ob-sample -- <seed>` (Oberon) |
| `oberon/ob-conformance` | The checks every game on the engine must pass, as a library for tests (Oberon) |
| `oberon/ob-script`, `oberon/ob-api` | The Luau script host and the engine's part of the script API (Oberon) |
| `oberon/ob-persist` | Saves, exports, crash reports and bug bundles (Oberon) |
| `oberon/ob-runtime` | The simulation thread, autosave, keyframes, rewind and shadow verification (Oberon) |
| `oberon/ob-ui-model` | Widgets, the developer overlay and the developer console, as data (Oberon) |
| `playground/pg-script`, `playground/pg-api` | What only Playground offers to scripts |
| `playground/pg-persist` | Playground's save files and their migrations, and scenarios |
| `playground/pg-runtime` | The app controller, conversation lines, settings, mods and what the window is shown of a town |
| `playground/pg-ui-model`, `playground/pg-render`, `playground/pg-app` | Playground's screens as data, the renderer, the game window |
| `playground/pg-cli` | The `pg` developer tool |
| `oberon/ob-cli` | The part of that tool any game can use, and `ob`, the tool of the sample game: `cargo run -p ob-cli -- help` (Oberon) |
| `data/base` | The base game's own content pack |
| `packs/cookbook/` | Sample packs, each with a golden in `packs/golden/` |
| `golden/` | Golden replay logs checked in CI |
| `fixtures/saves/` | Pinned save files that every build must keep loading |
| `scenarios/` | Scenario files run by `pg scenario run` (and CI) |
| `docs/reference/` | The binding specification (Blueprint, Design Document, Roadmap) |
| `docs/PLAN.md`, `docs/CHANGELOG.md` | The build plan and the list of changes |
| `docs/oberon/` | The engine: its architecture, decisions, and the plan and register of the split |

## 6. Troubleshooting

- **`link.exe not found`** → install the Visual Studio Build Tools C++ workload (step 1.3).
- **`cargo` is not recognized** → open a new terminal, or sign out and in, so `PATH` refreshes.
- **A test fails only on your machine** → that is valuable information, especially anything about *hashes* or *replays* (they must be identical everywhere). Run `cargo test -p pg-game 2>&1` and send me the failing test names and output.
- **Slow first build** → normal; dependencies compile once and are cached in `target/`.

## Packs with scripts (0.9)

```bash
# Check a pack: manifest, data, script lint (API names, capabilities, order-sensitive loops), load in the host.
cargo run -q -p pg-cli -- pack lint packs/cookbook/caffeine

# Run it headless for three days under golden hashes, then again rebuilding every VM at each day boundary.
cargo run -q -p pg-cli -- pack test packs/cookbook/caffeine
# After an intended change: record new golden hashes (packs/golden/<id>.json).
cargo run -q -p pg-cli -- pack test packs/cookbook/caffeine --update

# What scripts cost (use --release for real numbers).
cargo run -q --release -p pg-cli -- pack bench --pawns 200

# The generated API reference and editor type definitions; JSON Schema for pack files.
cargo run -q -p pg-cli -- pack docs
cargo run -q -p pg-cli -- pack docs --luau > pg.d.luau
cargo run -q -p pg-cli -- content schema templates

# Start a new pack.
cargo run -q -p pg-cli -- pack new my_pack packs/my_pack
```

The ScriptVm spike report with every measurement is `docs/spikes/scriptvm.md`.

## Playing the game (0.10)

```bash
# Open the game (needs a desktop; the first build takes a few minutes).
cargo run -p pg-app

# Developer aids.
cargo run -p pg-app -- --demo game      # new, options, ai, saved, game, drawer, focus, pause, overlay: open straight on a screen
cargo run -p pg-app -- --shadow 2       # re-run every keyframe span on 2 threads and compare (overlay, Time tab)
cargo run -p pg-app -- --pack packs/cookbook/caffeine   # also load a pack with scripts (developer use)
cargo run -p pg-app -- --smoke          # scripted session without a window; what CI runs
```

Saves, settings and bug bundles live in the per-user data folder (`%APPDATA%\Playground` on Windows,
`~/Library/Application Support/Playground` on macOS, `~/.local/share/Playground` on Linux); `--data-dir <folder>`
uses another one. Exports are written to `exports/` there and imports are read from `imports/`.

**Keys:** Tab / Shift+Tab and Up / Down move focus, Left / Right change choices and sliders, Enter or Space
press, Escape goes back (in the world it opens the pause menu), Space pauses and resumes, F3 shows the
developer overlay and the backtick key the developer console (both only after turning on Options, Developer mode; the console has a text filter and a button per type, Debug off by default). In the world: the controls are in the
bottom-right corner (the speed button opens a drawer); saving is in the pause menu (Escape). Drag to pan the map,
mouse wheel to zoom.

**What to try for the 0.10 checkpoint:** launch; New world (change the name, map size, residents); watch the
town run at 1x, 9x and 27x; pause; Escape and Save and go to main menu; Saved worlds (the picture, Load,
Export, Delete); Continue; Options (scale, window mode, autosave, language `pseudo` to see every string
transformed); Options, AI provider, Player2 (sign-in shows a code and link); close the window while a world
runs and relaunch to see it saved; Options, Developer mode, then F3 for the overlay; switch to another window
and back to see the centred "Welcome back" notice (Options can turn pause-on-focus-loss off).

## Gate scenarios and the soak (0.11)

```bash
# The three Stage 0 gate scenarios (about a minute in a debug build).
cargo run -p pg-cli -- scenario run scenarios/gate-stage0-town.json scenarios/gate-stage0-migrate.json scenarios/gate-stage0-scripts.json

# The 30-day soak with script packs and shadow verification (about 90 seconds in release mode, ten minutes in debug).
cargo run --release -p pg-cli -- scenario run scenarios/soak-30-days.json
```

## Pinned hashes: the pre-push rule

Anything that changes simulation state (a system, a data table, content, schema) changes pinned hashes:
`golden/dev-town-3days.json` (`pg replay <log> --rerecord`), `packs/golden/*` (`pg pack test <dir> --update`
for each cookbook pack), the `hash` pins in `scenarios/*.json` (including the 30-day soak, which only runs in
release), the town starting hash in `pg check`, and the saved fixtures. Before a milestone is pushed, run

```bash
cargo run --release -p pg-cli -- check --full
```

`--full` is `pg check` plus the soak, so every pin is compared in one report. `sh scripts/install-hooks.sh`
installs a git pre-push hook that runs it for you (`git push --no-verify` skips it knowingly). CI runs the
same checks, so a pin that passes here passes there.

## Releases

Pushing a release tag (`m*`, `x*` or `v*`) publishes a GitHub release. CI first runs the full checks and the
30-day soak on the three systems; if they pass, `.github/workflows/release.yml` builds the game from scratch on
each system, unpacks each package outside the repository and runs the smoke test on it, measures it with
`pg bench --all`, and publishes the packages, the checksums, the performance numbers (a table in the notes and
`bench-<platform>.json` files) and the list of merged pull requests. Numbers are compared with the previous
release. Everything before `v1` is marked as a pre-release.

```bash
cargo run --release -p pg-cli -- milestone --tag m2.8   # the local checklist, then the tag
git push origin m2.8                                    # publishes the release
```

A missed benchmark budget is shown in the notes but does not stop a release; a failing check, or a benchmark that
does not run, does. If a job fails for an outside reason, use "Re-run failed jobs" on the tag's CI run. To try the
packaging without releasing, run the "Release packages" workflow by hand (the result is attached to the run), or
locally:

```bash
cargo build --release --locked -p pg-app -p pg-cli
python scripts/release.py package --version test --out target/dist
python scripts/release.py verify target/dist/playground-test-windows-x86_64.zip
```

### Conversation lines (1.5)

```bash
# What an AI would be sent for the first conversation of a seed, the fallback lines, and whether a reply passes:
cargo run -q -p pg-cli -- ai dialogue-test --seed demo --reply '["Hello.","Hi there.","Nice day.","Yes."]'
cargo run -q -p pg-cli -- ai dialogue-test --tone cozy --filter off
```

### The action and system sample (2.7)

```bash
cargo run -p pg-app -- --pack packs/cookbook/tai_chi   # turn on developer mode, click a tai chi teacher
cargo run -q -p pg-cli -- pack test packs/cookbook/tai_chi   # its golden, in a small generated town
cargo run --release -q -p pg-cli -- scenario run scenarios/cookbook-tai-chi.json   # a shadow-verified week
# The same facts in the terminal (pawn_3 is a tai chi teacher in this town):
cargo run --release -q -p pg-cli -- residents inspect pawn_3 --seed pack-test --town 48x36 --water 10 --residents 10 --content data/base --content packs/cookbook/tai_chi --days 2
```

### The sample pack (1.8)

```bash
cargo run -p pg-app -- --pack packs/cookbook/hardy     # play with it; click a resident, see "What content packs are doing"
cargo run -q -p pg-cli -- pack test packs/cookbook/hardy   # its golden, with every VM rebuilt each day
cargo run --release -q -p pg-cli -- pack bench         # what the cookbook packs cost per tick
cargo run -q -p pg-cli -- pack docs                    # the API reference (hook points included)
```

### The 1.4b tools

```bash
cargo run --release -p pg-cli -- pins check --full     # every pinned hash, listed with expected and found values
cargo run --release -p pg-cli -- pins update --full    # re-record them all, show where the golden replay changed, verify
cargo run -p pg-cli -- schema check                    # the shape of a saved world against golden/schema-shape.txt
cargo run --release -p pg-cli -- bench --all           # time every target, write bench/reports/<date>-<commit>.json and .md
cargo run --release -p pg-cli -- bench --targets paths,crowd --baseline bench/reports/<older>.json
cargo run --release -p pg-cli -- milestone [--tag m1.5]   # format, deps, clippy, tests, check --full, smoke; then a status report
```

`pins update` leaves the changes in the working tree for you to review with `git diff` before committing.
`schema check` fails when a save changes without a schema bump or migration; while schema 4 is unshipped, `pg schema update` and `pg pins update` accept the change.

The gate report with every clause, its evidence and its command is `docs/gates/stage-0.md`.

## Needs, mood and residents (Stage 1)

```bash
# What a seed produces: households, occupations, starting relationships and shared memories.
cargo run -q -p pg-cli -- residents generate --seed demo --count 14

# Run a few residents for days on open ground and show needs, mood and capacities at the end.
cargo run -q -p pg-cli -- sim --seed demo --dev-map 40x30:0 --dev-pawns 4 --days 3 --content data/base --needs

# Watch the needs events (urgent, critical, collapsed, recovered, mood changes).
cargo run -q -p pg-cli -- sim --seed demo --dev-map 40x30:0 --dev-pawns 4 --days 3 --content data/base --events need.
cargo run -q -p pg-cli -- sim --seed demo --dev-map 40x30:0 --dev-pawns 4 --days 3 --content data/base --events mood.

# The inheritance forest of the content, and the actions (now with what each restores).
cargo run -q -p pg-cli -- content tree
cargo run -q -p pg-cli -- actions
```

The numbers (decay, thresholds, mood rules, meal times) are data in `data/base/data/game/`; edit them and re-run.


## The town generator (Stage 1, 1.2)

```bash
# Generate a town and draw it (H home, S shop, O office, C civic, @ gathering place, h a resident's home tile).
cargo run -q -p pg-cli -- worldgen preview --seed demo --size 64x48 --water 18 --residents 14

# The same town, lived in: a few days with needs, mood and capacities at the end.
cargo run -q -p pg-cli -- sim --seed demo --town 64x48 --residents 14 --days 4 --content data/base --needs

# See it on screen: create a world from the main menu (the New world screen has the size, residents,
# water and content-tone controls), or open one straight away.
cargo run -p pg-app -- --demo game
```

The size of buildings, the street spacing and the share of each building role are data in
`data/base/data/game/worldgen.json`. `pg check` includes a pinned starting hash for one seed so the generator is
proved identical on all three systems.

## The developer console

```bash
# The console's lines for a headless run: every event at its severity, from a level up, optionally filtered.
cargo run -q -p pg-cli -- sim --seed demo --town 48x36 --residents 10 --days 2 --content data/base --console warn
cargo run -q -p pg-cli -- sim --seed demo --town 48x36 --residents 10 --days 1 --content data/base --console debug --filter mood

# The window itself, open on a running town.
cargo run -p pg-app -- --demo console
```

## Frame-buffer captures

`--capture <file.png>` renders a screen, copies the finished frame straight out of the GPU frame buffer (what the
window shows, not a desktop screenshot), writes it as a PNG and quits. Use it with `--demo <screen>`; a separate
`--data-dir` keeps your own saves out of it. `--capture-frames <n>` (default 30) lets the screen settle first.

```
cargo run -p pg-app -- --no-vsync --data-dir shots-data --demo new --capture shots/new.png
```

Demo screens: new, options, ai, saved, game, inspector, journal, mods, mods-open, pause, overlay, console, drawer,
focus. The PNGs are uncompressed (large, exact); the encoder is in `playground/pg-app/src/capture.rs`.

## Preview builds

`cargo run -p pg-cli -- preview` (or `pg preview`) builds the game in release mode and saves it as
`preview/Playground-preview_<buildstring>.exe`, so you can double-click it instead of using a shell. The build
string is the short commit hash; with uncommitted changes it is `<hash>-dirty-<MMDD-HHMM>` (UTC), so different
work never shares a name. A passing `pg milestone` makes one too (`--no-preview` skips it). The folder is git-ignored
and keeps the newest 8. The program finds `data/base` by walking up from where it sits, so it runs from `preview/`
as it is; it uses your normal Playground data folder for saves and settings (add `--data-dir <folder>` to keep a
preview's saves apart).

## Story digests

A digest is what a seeded town did, as prose, recorded as a golden so a change in behaviour shows as a few lines to
read instead of a hash.

```
pg residents digest --seed digest-a --town 48x36 --residents 14 --days 10 --content data/base
pg residents digest --check golden/story-digest-small.txt     # compare; prints only the lines that differ
pg residents digest --update golden/story-digest-small.txt    # accept the change
```

The goldens (`golden/story-digest-*.txt`) are checked by `pg pins` and `pg check` (the month-long one by
`pg check --full`). A golden's first line holds its settings, so the file alone says how to regenerate it.
