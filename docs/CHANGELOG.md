# Changelog

Running list of changes to the project and its documentation, newest first. Started 2026-12-09; for everything before that, the full record is the git history and `docs/DECISIONS.md` (each milestone has a `D-nnn` entry), and accepted milestones are tagged `m0.1` to `m1.9`.

## Unreleased

### 2026-12-25
- Oberon X8 (D-110, Blueprint v3.34): the split is finished. The engine is in `oberon/` and the game in `playground/`; `pg-core` is now `pg-game`, and the empty `pg-worldgen` is gone. The engine crates are version 0.1.0 and have their own architecture document, `docs/oberon/ARCHITECTURE.md`. No behaviour, save, log format or hash changed, and no measurable cost. Report: `docs/gates/oberon-split.md`.
- New crate `ob-cli`: the developer commands any game can use. `pg` is built from it and keeps every command; `ob` (`cargo run -p ob-cli -- help`) is the same tool for the sample game.
- `pg help` lists the engine's commands first, and four that were missing: `ai login`, `ai dialogue-test`, `content hash` and `replay --rerecord`. A wrong call of `rand`, `hash` or `id` prints one line instead of the whole help.
- New check `scripts/check_engine_alone.py`, also in CI: the engine builds, passes its tests and runs its tool in a copy of the tree without Playground.
- The engine version packs can ask for (`engine` in `pack.json`) is 0.1.0, was 0.0.1. A pack that asks for `>=0.0.1` loads as before.
- The engine crates name nothing of Playground any more (D-109, Blueprint v3.33, first part of Oberon X8): the names a player's AI keys are stored under, the Player2 client id, the prompt for conversation lines, the components for needs and interaction points, and the name in the JSON Schemas come from the game. Every value is the one it was, so stored keys are found as before. Closes DF-092.
- Fixed: after a time scrub the journal window kept listing what happened after the chosen tick until the world ran again (S-082).
- Oberon X7 (D-108, Blueprint v3.32): saves, scripts, the simulation loop and the building blocks of the screens now belong to the engine. New crates `ob-api`, `ob-script`, `ob-persist`, `ob-runtime` and `ob-ui-model`; the `pg-` crates of the same names keep what only Playground has. No engine crate depends on the game any more. No behaviour, save, log format, pack or hash changed, and no measurable cost.
- `ob-sample` asks packs one question (how much a tree grows), and the engine's script, save and loop tests run on it.
- API reference: Playground's own functions and types are listed after the engine's. Script errors about numbers and random draws name the `eng.*` functions.
- `pg schema check` names the right file to add a migration to.
- Docs: DF-095 (a version for a game's own script area) and DF-096 (settings, mods, thumbnails and generic screens for a second game) added; DF-092 (Playground names inside engine crates) moved to X8. The Blueprint now says keyframes are three simulated hours apart, as they always were.
- Oberon X6 (D-107, Blueprint v3.31): the engine no longer knows about minutes, schedule slots or days. It counts ticks, and a game supplies a calendar with named boundaries; a system runs every so many ticks or on one of those boundaries. Playground's calendar is unchanged and lives in `pg-core`. No behaviour, save, log format or hash changed, and no measurable cost.
- `ob-sample` now has days and seasons of different lengths, and its trees drink four times a day.
- A system that waits for a boundary the game does not have is refused when it is registered, instead of silently never running.
- Docs: DF-094 added (budgets and detail levels for systems).
- Oberon X5 (D-106, Blueprint v3.30): the tick, commands and replay now belong to the engine. `ob-kernel` runs the systems, the input queue, replay (with diff and bisect) and the shadow check for any game; Playground declares its commands, system slots, services, event kinds and sentences. The event catalog moved to `ob-content`. No behaviour, save, log format or hash changed, and no measurable cost. DF-076 closed.
- New crate `ob-sample`: a small orchard game that uses only engine crates (`cargo run -p ob-sample -- <seed>`). New crate `ob-conformance`: nine checks on determinism, saves and replay that both games pass.
- Fixed: `pg replay --bisect` on two trimmed logs could report a later tick than the one where they first differ.
- The error for a file that is not a replay log now says "not a playground-replay log".
- Oberon X4 (D-105, Blueprint v3.29): the world now belongs to the engine. `ob-kernel` has `World<G>`, and a game plugs in its own tables, schema version, hash domain and random streams by implementing two traits. Playground's settings and tables are under `world.game`; `WorldState` is an alias of `World<Playground>`. The clock, the pack component store and the hook mechanism moved to the kernel too. No behaviour, save, format or hash changed, and no measurable cost. DF-074 and DF-075 closed, DF-076 narrowed.
- Release builds now stop on an integer overflow in our own code instead of silently wrapping to a wrong number (D-104, Blueprint v3.28, DF-086 closed). During a tick the crash guard catches it, as it does any other bug. `scripts/check_deps.py` fails if the setting is turned off; it now needs Python 3.11 or newer. No hash, save or format changed, and no measurable cost.
- Docs: DF-093 added (separate debug symbols, the other half of DF-086).

### 2026-12-23
- Oberon X3 (D-103, Blueprint v3.27): the host, content and AI crates are now Oberon crates (`ob-host`, `ob-host-os`, `ob-content`, `ob-ai`). Playground's game tables (needs, moods, occupations, conversation and the rest) moved from the content crate to `pg-core`, behind a new `GameTables` trait in `ob-content`. `scripts/check_deps.py` now refuses an engine crate that depends on a game crate, with one listed exception until X7. No behaviour, save, format or hash changed.
- Docs: DF-092 added (Playground names left in the new engine crates, for X7); DF-086 moved to its own pull request before X4.
- Fixed: a generated town of more than 41 residents could hold two people with the same full name (seed `ej`, 47 residents). A repeated name is now passed over. Found by a randomised test in the nightly CI run; no golden moved.
- CI: jobs that GitHub never started because no machine was free are run again automatically, up to nine times (D-102, DF-087 closed). Jobs that ran and failed are not.
- CI: a yanked crate is now a warning in the `cargo-deny` job instead of a failure (D-101). Security advisories, licences and sources still fail it, and `pg milestone` still fails on yanked crates.
- Stage 2.8, the Stage 2 gate (D-099, report `docs/gates/stage-2.md`): scenario soaks can watch residents' shared plans at every slot boundary (`plans`); new scenarios `gate-stage2-town` and `gate-stage2-pack`, both in `pg check`; the 30-day soak gains limits on open plans, plan rows and shared-plan memories.
- Fixed: a replan could move a reschedulable plan for one resident and not the other. Both now move, or the plan fails with the reason. No existing golden moved.
- Docs: deferral walk (DF-057 closed; DF-002, DF-047, DF-074, DF-075, DF-076 re-targeted; DF-088 to DF-091 added).
- Releases (D-100): pushing a release tag (`m*`, `x*`, `v*`) now publishes a GitHub release with Windows, Linux and macOS packages, checksums and the performance numbers of each system compared with the previous release, once the full checks and the soak pass. New `scripts/release.py` (with tests) and `.github/workflows/release.yml`. Applies to new tags only.
- `pg bench` reports also record the processor, the cost of one tick, tenths of a millisecond, and whether a benchmark failed to run or only missed its budget.
- Docs: the agent working files `CLAUDE.md`, `docs/TODO.md` and `docs/SUGGESTIONS.md` are no longer tracked; they are git-ignored and kept in the local checkout. README, BUILDING, PLAN, UI-DESIGN and the Oberon documents no longer link to them and were corrected to the current state.
- Stage 2.7, the cookbook sample for actions and systems (D-098, Blueprint v3.26): `packs/cookbook/tai_chi` adds the action `tai_chi.practise`, the `settle` system, a `task.done` handler, a `commitment.accept_modifier` hook and an occupation that uses the action. New pack golden (with VM reload) and `scenarios/cookbook-tai-chi.json` (a week in a generated town, shadow-verified on two threads). No existing golden moved.
- Inspector: actions added by a pack are named with their pack; developer mode shows the data packs keep on a resident and what changes it, plan answers that packs moved, and what packs would answer per known person. `pg residents inspect` prints the same and now runs script packs. DF-082 closed.
- Plan answers record which pack moved them (`regard_by` beside `regard_shift`, on refusals as well as acceptances, kept while the plan is under way).
- Fixed: the inspector showed a raw string key for an occupation added by a pack; it now uses the occupation's own name.
- `pg pack test` runs a pack that registers actions in a generated town and reports how often each action ran. `pg check`, CI and `pg pack bench` include the new pack.
- Build: `owned_ttf_parser` 0.25.1 to 0.25.3 and `ab_glyph` 0.2.32 to 0.2.33 (the release that matches it) in `Cargo.lock`; the old `owned_ttf_parser` was yanked, which had `cargo-deny` failing on `main` too.
- Docs: PLAN, TODO, DEFERRALS, BUILDING, SUGGESTIONS (S-079).

### 2026-12-09
- Script API namespace (D-097, your decision): engine areas are now canonical under `eng.*` (`eng.components`, `eng.field`, `eng.systems`, `eng.hooks`, `eng.events`, `eng.pack`, `eng.rand`, `eng.math`, `eng.log`); `pg.actions.register` stays `pg.*`; the 0.1 `pg.*` names keep working as aliases through API 0.x; `events.on` is `eng.events.on` only. Generated docs, `pg.d.luau`, the content lint and the `pg pack new` scaffold follow. ED-008 accepted, Oberon ROADMAP §8 Q2 answered, DF-084 closed, Blueprint v3.25 §23.1 and §23.7. Hash-neutral; 981 tests.
- Build: `Cargo.lock` updates (url, serde_json, serde, and the yanked async-executor and pin-project-lite) so `cargo-deny` passes on new advisories.
- Stage 2.6, modding API 0.2 (D-096, Blueprint v3.25): `pg.actions.register` (pack actions in the closed registry, attributed precondition failures), `eng.events.on` (first drafted as `pg.events.on`) read by the new built-in EventSystem (slot 12, every tick), the `commitment.accept_modifier` hook, the wall-clock script watchdog recorded as a `QuarantinePack` input, `pg api docs` / `pg api version`, `pg content lint` aware of pack actions. `API_VERSION` 0.2; cookbook manifests now `>=0.1 <0.3`. No golden moved.
- Tests: 21 new (API table, VM registration and hostile corpus for actions and events, EventSystem delivery rules, the commitment hook, `QuarantinePack`, and `crates/pg-script/tests/api02.rs`: a pack action in a generated town, attribution, event tallies, VM-reload replay, safe mode, misbehaving handlers, watchdog replay). 978 pass.
- Docs: DEFERRALS closes DF-004, DF-017, DF-019 and adds DF-080 to DF-084; DF-006 updated; PLAN marks 2.6 done; TODO, SUGGESTIONS (S-077, S-078), Oberon roadmap note.
- Docs: `docs/oberon/ROADMAP.md`, the plan for making Playground a game that runs on Oberon (steps X3 to X8), proposed for review (D-095).
- Docs: proposed decisions ED-015 to ED-018 (`docs/oberon/DECISIONS.md`); deferrals DF-077 (Combat Engine re-base, out of scope), DF-078 (`fx` and space traits), DF-079 (module promotion); suggestions S-075 (sample game and conformance suite) and S-076 (the "no `ob-*` on `pg-*`" check); TODO and Oberon index updated.
- Docs: this changelog created.
- Docs: split order settled, keep the interleave (Stage 2.6 to 2.8 before X3).

## Summary of earlier history

- 2026-11-07: Oberon X2, open entity kinds and the slot registry, hash-neutral (D-094, Blueprint v3.24).
- 2026-11-06: Oberon X1, `ob-canon` and `ob-kernel` carved out of `pg-core`, hash-neutral (D-093, Blueprint v3.23); Oberon direction and register (D-092, Blueprint v3.22).
- 2026-10-29 to 2026-10-30: Stage 2 milestones 2.0 to 2.5 (D-086 to D-091); Stage 1 closed and tagged `m1.9` (D-085).
- 2026-10-06 to 2026-10-29: Stage 0 and Stage 1 (D-001 to D-084).
