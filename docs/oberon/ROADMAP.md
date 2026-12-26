# Playground on Oberon: split plan and roadmap

**Status:** accepted (D-095; merged 2026-12-09). X3 (D-103, 2026-12-23), X4 (D-105, 2026-12-25), X5 (D-106, 2026-12-25), X6 (D-107, 2026-12-25) X7 (D-108, 2026-12-25) and X8 (D-109 and D-110, 2026-12-25) are built: the split is finished, report `docs/gates/oberon-split.md`. Next would be X9, a separate decision.
**Builds on:** D-092 (Oberon exists), D-093 (X1), D-094 (X2), `docs/oberon/ENGINE-VS-GAME.md` (the register), `docs/proposals/engine-extraction.md` (the reasoning), Blueprint §2.1 (the binding layering and extraction invariants).
**Scope:** Playground and Oberon only. Combat Engine is out of scope for this project (see §6).

---

## 1. The short version

1. **Goal.** Playground stops being "a game and an engine in one workspace" and becomes **a game that runs on Oberon**: every `ob-*` crate builds, tests and runs with no `pg-*` crate in its dependency tree, and Playground is a set of `pg-*` crates (premise, game data, app, renderer, CLI plug-in) on top of it.
2. **Where we are.** X0 to X2 are done: `ob-canon` and `ob-kernel` exist (hashing, ids, tables, RNG, numerics, reader, vectors, open entity kinds, the slot order rule). That is about 3,400 of roughly 84,000 lines. Everything else still lives in `pg-*` crates.
3. **The real problem is the direction of the arrows, not the kernel.** Reading the dependency graph, the engine-shaped service crates all import the game: `pg-runtime`, `pg-persist`, `pg-script`, `pg-ai`, `pg-ui-model` and `pg-cli` depend on `pg-core` and name its concrete `WorldState`, `Command`, `Sim` and `ReplayLog`. The register calls these crates "SERVICE, moves nearly as is", but for four of them that is not true: they have to become generic over the game before they can be Oberon crates. This plan puts that **dependency inversion** at its centre.
4. **How.** Six steps, X3 to X8, each one pull request, each **hash-neutral** (every golden, digest, pin, scenario and fixture byte-identical), each leaving `pg check --full` green. The core idea is one `Game` trait in the kernel that a game implements once (its state tables, commands, calendar, kinds, slots, streams, hash domain), and services that are generic over it.
5. **Proof without Combat Engine.** The register used Combat Engine as the "second consumer" that proves a mechanism is general (ED-004). With Combat Engine out of scope, this plan adds a tiny in-repo **sample game** (`ob-sample`, a few hundred lines, no UI) and a reusable **conformance suite** (`ob-conformance`) that every Oberon game runs. If the sample game needs anything from `pg-*`, the boundary is wrong.

---

## 2. What the code says today

Line counts are `src/` totals at `8b1e161`, before X3; crate names are those of that commit.

| Crate | Lines | Depends on | Reading |
|---|---:|---|---|
| `ob-canon` | 1,015 | nothing | Oberon, done (X1) |
| `ob-kernel` | 2,401 | `ob-canon` | Oberon, done (X1, X2) |
| `pg-host` | 1,736 | nothing | engine-shaped and already clean: rename only |
| `pg-host-os` | 526 | `pg-host` | engine-shaped and already clean: rename only |
| `pg-api` | 736 | nothing | clean, but holds the `pg.*` API tables: split machinery from Playground's namespace |
| `pg-content` | 8,556 | `ob-canon`, `pg-api` | clean of `pg-core`, but `gamedata.rs` (about 2,500 lines) is Playground's tables (seam S8) |
| `pg-core` | 25,186 | `ob-*`, `pg-content`, `pg-host`, `pg-api` | kernel machinery still mixed with the premise (seams S2 runner, S3, S4, S5, S9) |
| `pg-ai` | 3,892 | `pg-core` (`canon`, `hash` only) | nearly clean: point it at `ob-kernel` |
| `pg-script` | 3,378 | `pg-core` (`rng`, `id`, `world`, `pipeline`, `hooks`, `ext`) | needs the world and pipeline to be generic |
| `pg-persist` | 4,797 | `pg-core` (`world`, `replay`, `sim`, `input`, `commands`) | needs generic world, commands and replay |
| `pg-ui-model` | 7,322 | `pg-core` (`id`, `map`) | shell; the map palette is Playground's |
| `pg-runtime` | 7,937 | `pg-core` and every service | needs everything generic; also holds Playground's app controller |
| `pg-render` | 1,916 | `pg-ui-model` | the game's renderer (ED-010: a game owns its renderer) |
| `pg-app` | 3,389 | everything | the Playground binary |
| `pg-cli` | 7,534 | everything | split: generic `ob` commands and Playground's plug-in (ED-013) |
| `pg-worldgen` | 1 | stub | folds into the game |

Things inside `pg-core` that are Playground's but sit in kernel-shaped code (each becomes a registration, not a kernel type):

- `WorldState` hard-codes 14 tables (`maps`, `pawns`, `households`, `relationships`, `journal`, `commitments`, `town`, `probe`, ...) and lists them by hand in `table_hashes()`.
- `Command` holds `GenerateTown`, `RecordDialogue` and some 20 `Dev*` commands in one enum.
- `pipeline::Services` holds `PathCache` and `MoveCosts` (tile pathfinding) beside the batch executor and hook host.
- `TickCtx` carries `&mut WorldState` and `TimeFlags { minute, slot, new_day }`.
- `rng::Stream` names Playground's streams (DF-074); the hash domain tag `"pg-rows-v1"` is fixed (DF-075).
- `hooks`, `ext`, `events` and `reason` machinery still live in `pg-core` (DF-076).

A helpful fact for hash neutrality: `combine_table_hashes` and the saved world both go through `Canon::map`, which sorts keys. So a world assembled from "kernel tables + game tables" hashes and saves identically to today's as long as each table keeps its name and canonical form. Registration order cannot change a hash.

Baseline checked while writing this plan: the workspace builds on the pinned toolchain (1.99.0) and `cargo test --workspace` passes on Linux (957 tests, 0 failures).

---

## 3. Target shape

```
GAME (Playground)     pg-game        premise: pawns, schedule, commitments, social, conversation, life,
                                     town, tile map, worldgen, Playground's commands, calendar and tables
                      pg-data        (folded into pg-game unless it earns its own crate) Playground's content tables
                      pg-app         the binary (window, screens wiring)
                      pg-render      the renderer
                      pg-cli-plugin  the `pg` subcommands of the `ob` tool (residents, sched, worldgen, map ...)
                      data/base, packs/, golden/, fixtures/, scenarios/
                                   │ depends on
OBERON  SHELLS        ob-runtime     loop, run states, autosave, keyframes, shadow verification, worker pool
                      ob-ui-model    widget tree, events and effects, generic screens (game screens plug in)
        SERVICES      ob-host  ob-host-os  ob-api  ob-content  ob-script  ob-persist  ob-ai
        KERNEL        ob-kernel      Game trait, World<G>, state modules, Sim<G>, pipeline runner, input,
                                     replay, events, reasons, hooks, ext, tick and Calendar, plus today's
                                     hash, id, num, read, rng, table, slot, vectors
                      ob-canon
        PROOF         ob-sample      a tiny headless game that uses only ob-* crates
                      ob-conformance generic determinism, save and replay tests any game runs
        TOOL          ob (CLI)       check, pins, bench, digest, pack, schema, strings, content, milestone ...
```

Rules (extending Blueprint §2.1, enforced by `scripts/check_deps.py`):

- **No `ob-*` crate depends on a `pg-*` crate.** This is the single check that proves the split. It is added to `check_deps.py` in X3 as an allowlist of known violations that shrinks every step and must be empty at X8 (it has been since X7).
- The kernel keeps every existing rule (ED-003).
- `mlua` only in `ob-script`; `wgpu`, `winit`, `egui` only in `pg-app`, `pg-render` (and later a shared shell, if one is ever promoted).
- Modules (`ob-actions`, `ob-mind`, `ob-space-grid` ...) are **not** created in this plan: with one game there is no evidence to promote them (ED-004). They stay in `pg-game` behind the seams and are listed as DF-079.

---

## 4. The central abstraction

The original sketch. **X4 built its world half, with differences** (ED-020, Blueprint §2.1): the kernel's fields sit directly on `World<G>` instead of in a `KernelWorld`, `Game` also carries `SCHEMA_VERSION`, and `State` describes its tables in one method. **X5 built the tick half** (ED-021): `Command`, `Setting`, `Services`, `slots`, `system`, `pipeline` and the replay format joined the trait. **X6 built the calendar** (ED-022): `Calendar` names its boundaries, and `Cadence` is the kernel's.

```rust
/// Everything Oberon needs to know about one game. Implemented once per game.
pub trait Game: Sized + 'static {
    type State: StateModule;         // the game's tables: canonical form, per-table and per-row hashes,
                                     // schema version and migration
    type Command: GameCommand;       // the game's commands: canonical form, ordering, validation, apply
    type Calendar: Calendar;         // turns ticks into boundary flags (Playground: minute, slot, day)
    type Services: Send;             // per-run helpers the game's systems need (Playground: path cache,
                                     // move costs); never hashed or saved
    const HASH_DOMAIN: &'static str; // Playground: "pg-rows-v1" (unchanged)
    fn kinds() -> &'static KindSet;
    fn slots() -> &'static SlotSet;
    fn streams() -> &'static StreamSet;
    fn systems(content: &ContentSet) -> Vec<Box<dyn System<Self>>>;
}

pub struct World<G: Game> {          // what is saved and hashed
    pub kernel: KernelWorld,          // schema, meta, clock (tick), id counters, rng counters, ext store
    pub game: G::State,
}
```

Choices and why:

- **Static generics, not a runtime plug-in registry, for the hot path.** `Sim<G>`, `World<G>` and `TickCtx<G>` are monomorphised, so a tick costs what it costs today (no string lookups, no dynamic dispatch per row). Registries (`KindSet`, `SlotSet`, `StreamSet`, table names) stay as data because tools, mods and reports read them.
- **Systems stay boxed trait objects**, as they are now, because packs add systems at load time.
- **The kernel world is small on purpose.** Journal, town, households and the rest are Playground's tables in `G::State`. The `probe` table is Playground's developer scaffolding (DF-007).
- **Commands split in two:** kernel commands (advance, snapshot marker, kernel-level dev commands) and `G::Command`. The input log keeps its encoding and the `(tick, kind, actor, seq)` order, so old logs replay.
- **The calendar is a trait with boundary flags**, so a turn-based or 100 Hz game is expressible later without the kernel knowing about minutes.

The shape of the world half is ED-020. `apply` is a method of the command (`GameInput`, ED-021).

---

## 5. Steps

Every step: one pull request into `main`; a Blueprint bump with §2 and §2.1 rewritten as built; a `D-nnn` and, where it is an engine choice, an `ED-nnn`; the deferral walk for entries due; `pg check --full`, the dependency check and the deferral check green; `pg bench` within 5% of the step before (recorded); **no re-pin**. Inside a step the work is done strangler-style: introduce the trait in `ob-kernel`, implement it for the existing Playground type, move the callers over, then move the code, with a green build at each commit.

| Step | Work | Size | Done when |
|---|---|---|---|
| **X3 Clean services and the content split** ✅ (D-103) | Rename the already-clean crates: `pg-host` to `ob-host`, `pg-host-os` to `ob-host-os`. Split `pg-content` (S8): schema machinery, packs, manifest, validator, settings, strings, diff, reports become `ob-content`; `gamedata.rs` (Playground's tables) moves to the game side (into `pg-core` for now). Point `pg-ai` at `ob-kernel` so it no longer needs `pg-core`, then rename it `ob-ai`. Add the "no `ob-*` on `pg-*`" rule to `check_deps.py` with the shrinking allowlist. | S | Four more `ob-*` crates; `pg-core` no longer reaches into content internals; content hash unchanged |
| **X4 Kernel world and state modules (S3)** ✅ (D-105) | `Game` and `StateModule` traits; `KernelWorld` (schema, meta, clock, id counters, rng counters, ext); Playground's 14 tables become `pg-core`'s `State`; `table_hashes()`/`row_hashes()` assembled from the kernel plus the game; the hash domain becomes `G::HASH_DOMAIN` (closes DF-075); RNG streams registered per game (closes DF-074); `hooks` and `ext` machinery move to `ob-kernel` (part of DF-076). Save canonical form unchanged, `SCHEMA_VERSION` unchanged. | L | `WorldState` is a type alias for `World<Playground>`; every pin identical; save fixtures load unchanged |
| **X5 Generic tick, commands and replay (S2 runner, S4, S9)** ✅ (D-106; the event catalog went to `ob-content`, ED-021) | `System<G>`, `TickCtx<G>`, the `Pipeline` runner, `Sim<G>`, the input queue and `ReplayLog` (with diff, bisect and shadow verification) move to `ob-kernel`, generic over `G`; so does event delivery to packs (`PackHost`, which X4 left behind because it needs `TickCtx`). `Command` splits into kernel commands and `pg-core`'s `PgCommand` (`GenerateTown`, `RecordDialogue`, the `Dev*` set). `events` and `reason` machinery move; Playground's event kinds and sentence table are registered (closes DF-076). `pipeline::Services` becomes `G::Services`. **New:** `ob-sample` (a headless toy game: one kind, two tables, two systems, one command) and `ob-conformance` (same seed same hash, split run equals whole run, snapshot and restore equal, save round trip, replay and bisect, run for both games). | L | The golden replay, scenarios and digests identical; `ob-sample` passes `ob-conformance` using only `ob-*` crates. **Checkpoint for you:** the kernel boundary is proven |
| **X6 Calendar and cadence (S5)** ✅ (D-107; the sample game's calendar has seasons of unequal length) | The kernel counts ticks; a `Calendar` trait produces boundary flags; Playground's minute, slot and day calendar (`TICKS_PER_GAME_MINUTE = 10`, slot minutes from settings) moves to `pg-core`; cadence (`Tick`, `Minute`, `Slot`, `Day`) becomes "every N ticks or on a named calendar boundary". `ob-sample` uses a different calendar to prove it (since X5 its day is 60 ticks and has no minutes or slots). "Day" in kernel names (`DayHash`) goes with it. | M | No minute, slot or day in `ob-kernel`; pins identical |
| **X7 Invert the services** ✅ (D-108; each service has a small trait of its own instead of one more on `Game`, ED-023) | `pg-persist`, `pg-script` and `pg-api` (machinery; `pg.*` tables stay with the game) become `ob-persist`, `ob-script`, `ob-api`, generic over `G`. `pg-runtime` splits: the loop, run states, autosave, keyframes, rewind, shadow verification, worker pool and snapshot publisher become `ob-runtime`; Playground's app controller and screens stay game-side. `pg-ui-model` splits the same way (`ob-ui-model` for widgets, events, effects and the developer overlay; the map palette and Playground screens stay). Script namespaces: engine areas under the engine prefix, `pg.*` unchanged for packs (ED-008). | L | `check_deps.py` allowlist is empty; every `ob-*` crate builds and tests alone (`cargo test -p ob-...` with no `pg-*` compiled); cookbook packs and the hostile corpus pass unchanged |
| **X8 Playground as a consumer** ✅ (D-109, D-110; `ob` is the tool of the sample game and `pg` the one of Playground, not an alias, ED-024; tags not set) | `pg-core` becomes `pg-game` (name to confirm); `pg-worldgen` folds in; the workspace is laid out as `oberon/` and `playground/` folders; `pg-cli` becomes the `ob` tool with Playground's commands as a plug-in (ED-013), keeping `pg ...` working as an alias; Oberon gets its own `docs/oberon/ARCHITECTURE.md` (the kernel contract, moved out of the Playground Blueprint); Oberon crates get version 0.1.0. Gate report `docs/gates/oberon-split.md`. | M | The gate: Playground runs, saves, loads and replays exactly as before; `ob-sample` builds with Playground deleted from a scratch copy of the tree; tags `ob-v0.1.0` and `m-split` |
| X9 (later, separate decision) | Oberon moves to its own repository; Playground pins a tag and runs a drift gate (ED-006, ED-011) | M | Not part of this plan's gate |

Rough effort: X3 one session, X4 and X5 two to three sessions each, X6 one, X7 two to three, X8 one to two. Each step is a separate pull request you can review and merge on its own.

---

## 6. Changes to the earlier plan

This plan keeps the doctrine, the register and every locked `ED` decision. It changes the step list because Combat Engine is out of this project's scope:

| Earlier step (proposal §7.3) | Here |
|---|---|
| X3 composable world and generic replay | split into X4 (world) and X5 (tick, commands, replay); the content split S8 moves earlier, to X3 |
| X4 tick and calendar | X6 |
| X5 `fx` and space traits from Combat Engine | **deferred** (DF-078): nothing in Playground needs fractions or a second kind of space yet |
| X6 re-base Combat Engine | **out of scope** (DF-077); ED-014 is parked, not reversed |
| X7 promote proven modules | **deferred** (DF-079): needs a second real game; modules stay in `pg-game` |
| X8 own repo, semver, drift gates, shared CLI | the shared CLI and versions are in X8 here; the repository move is X9, decided later |
| (new) | service inversion (X7), sample game and conformance suite (X5) |

---

## 7. Risks and how each is handled

| Risk | Handling |
|---|---|
| **Hash or save drift** during a large generic refactor | Hash neutrality is the acceptance test (ED-005); per-table and per-row hashes localise any drift to one table; the golden replay, digests, scenarios and save fixtures run in every commit; `Canon::map` key sorting means registration order cannot move a hash |
| **X4 and X5 become a big-bang change** | Strangler pattern (trait first, implement for the old type, move callers, move code); a green build at every commit; the step is split into several commits inside one pull request, and can be split into two pull requests if it grows |
| **Generic types slow the build or the tick** | Static generics only on the hot path; `pg bench` recorded at each step with a 5% budget; build times measured before X4 and after X7 |
| **Over-generalising with one game** | `ob-sample` is the second consumer for the kernel only; no `ob-` module is created without a real second game (ED-004, DF-079) |
| **Stage 2 stalls** | Stage 2.6 to 2.8 go first (§8, answered; 2.6 done 2026-12-09, D-096: its new core pieces, the EventSystem, the `HookHost` event and overrun methods and `ActionRegistry::with_extra`/`Pipeline::replace_actions`, name no Playground type, so X5 and X7 can move them; the script namespace is `eng.*`, D-097); 2.6 and 2.7 should keep new code behind the existing seams so X5 and X7 can move it. Whichever order you choose, no step mixes behaviour changes with extraction (Blueprint §2.1 invariant 5) |
| **Mods break** | Pack manifests, `pg.*` names and API 0.1 are unchanged; cookbook packs and the hostile corpus are part of every step's checks |
| **Spec drift** | The Blueprint is bumped in the same pull request as each step; Oberon's own architecture document starts at X8 |
| **Long-lived branches conflict** | One step, one pull request, merged before the next starts |
| **Cross-platform differences** (you work on Windows, this plan was checked on Linux) | The pull request CI runs the three-system matrix; each step's pull request waits for it |

---

## 8. Questions for you

1. **Order against Stage 2.** **Answered 2026-12-09: keep the agreed interleave.** Stage 2.6 to 2.8 go first; X3 starts after the Stage 2 gate (2.8). The original question follows for the record. The agreed interleave (§7.5 of the proposal) put the risky steps after the Stage 2 gate (2.8). This plan recommends doing **X3 to X8 before 2.6**, because 2.6 (mod API 0.2) and 2.7 (a pack that adds a system and an action) change `pg-script`, `pg-api` and the pipeline, which are exactly the crates X5 and X7 move; building them once on the final shape is cheaper than building them and then moving them. Alternative: keep the interleave (2.6 to 2.8 first).
2. **Engine script namespace.** **Answered 2026-12-09: `eng.*`** (D-097, ED-008 accepted), built in Stage 2.6. The original question follows for the record. ED-008 (provisional) says `eng.*` for engine areas. With the engine named Oberon and the crates `ob-`, `ob.*` may read better. Recommendation: `ob.*`, decided before X7.
3. **Game crate name** at X8. **Answered 2026-12-25: `pg-game`.**
4. **Separate repository** (X9): recommended later, once a second game exists or Oberon changes rarely.

---

## 9. Working-file changes made with this plan

- `docs/CHANGELOG.md` created (your scaffold list asks for one; the repository did not have it). `docs/PLAN.md` remains the game's phase plan and this file is the split's roadmap.
- `docs/DECISIONS.md` D-095 (proposed), `docs/oberon/DECISIONS.md` ED-015 to ED-018 (proposed).
- `docs/DEFERRALS.md` DF-077 to DF-079.
- Suggestions S-075 (sample game and conformance suite) and S-076 (the "no `ob-*` on `pg-*`" check).
- `docs/oberon/INDEX.md` lists this file.
