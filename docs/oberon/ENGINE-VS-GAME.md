# Oberon — engine vs game register (X0, updated for X1 to X8)

**Decisions:** D-092 (Playground), ED-001 to ED-010 (`docs/oberon/DECISIONS.md`). **Status:** draft for review, step X0 of `docs/proposals/engine-extraction.md`. X1 and X2 have moved `ob-canon` and `ob-kernel` (D-093, D-094), X3 the clean services (D-103), X4 the world (D-105), X5 the tick, commands and replay (D-106), X6 the calendar (D-107) X7 the services (D-108) and X8 the folders, the names and the tool (D-109, D-110). `pg-core` is called `pg-game` since X8; sections 2 and 4 to 7 keep the name it had when they were measured. File paths below that start with `crates/` are the old ones.

**What this is.** The authoritative boundary between **Oberon** (the engine) and the **games** built on it (Playground, Combat Engine, later others), written the way Chimera writes `ENGINE-VS-GAME.md` and used the same way: every module gets one verdict and a destination, and no code moves until its row is agreed. Chimera's documents are the *reference*; this register is built from Playground's actual architecture and from what Combat Engine proved by forking it.

**Starting point.** Oberon is Playground's core, generalised. Nothing is rewritten for its own sake: a kernel module is moved, a seam is opened, a game module is left where it is.

---

## 1. Doctrine

1. **Oberon owns general mechanism; a game owns premise.** An item is engine-owned if a second, unrelated game would want the same mechanism with different data. It is game-owned if it only means something inside one game's fiction. When unsure, it stays in the game, behind a seam, until a second consumer needs it (ED-004, "promotion on evidence").
2. **Evidence beats opinion.** The second consumer exists and is measurable. Verdicts below cite the measured overlap between `pg-*` and the Combat Engine copy (`ce-*`), taken against baseline `a80562e` (section 7 gives the method).
3. **Extraction is hash-neutral.** Every Playground golden, digest, pin and scenario stays byte-identical across each step. A step that needs a re-pin is not an extraction (ED-005).
4. **One owner.** Once split, an Oberon crate changes only in the Oberon tree. Games configure, then extend, then upstream (ED-006).
5. **The existing rules stay.** `forbid(unsafe_code)`, no floats, no `HashMap`/`HashSet`, no clocks, no `rand`, no `unwrap`/`expect`/indexing on data-derived values in the kernel; only the core writes world state; all Luau through `ScriptVm`; keys never reach logs or saves.

### Verdict vocabulary

| Verdict | Meaning |
|---|---|
| **KERNEL** | Mandatory part of every Oberon game. Moves to the kernel crates. |
| **MODULE** | Optional, reusable engine module. Today it is game-shaped; a generic version is promoted only when two games use it (step X7). |
| **SEAM** | Mechanism is engine-owned but it is currently hard-wired to Playground (closed enum, concrete struct). The fix is in section 3. |
| **SERVICE** | Engine service crate (content, persist, script, host, AI). Moves nearly as is. |
| **SHELL** | Presentation/runtime. Shared later (X8); not part of the first kernel release. |
| **GAME** | Stays in Playground. |
| **FIXTURE** | Dev/test scaffolding; stays with its owner. |

---

## 2. Measured overlap with Combat Engine

Combat Engine copied Playground and rewrote what it needed. For every file present in both trees, "changed" is the count of differing lines after normalising the `pg`/`ce` prefix (and line endings). Low numbers mean a file is already engine-shaped.

### 2.1 Core (`pg-core`, 27,045 lines)

| File | Lines | Changed in CE | Reading |
|---|---:|---:|---|
| `hooks.rs` | 129 | 0 | identical |
| `num.rs` | 221 | 0 | identical |
| `capacity.rs` | 202 | 0 | identical |
| `rng.rs` | 595 | 2 | identical but for a stream/domain tag |
| `hash.rs` | 133 | 2 | identical but for the hash domain tag (`"pg-rows-v1"` is still in CE) |
| `pawn.rs` | 604 | 3 | shared actor-position record |
| `read.rs` | 277 | 4 | identical |
| `ext.rs` | 420 | 7 | identical |
| `events.rs` | 684 | 7 | identical (event kinds differ in data) |
| `table.rs` | 191 | 8 | identical |
| `vectors.rs` | 211 | 8 | identical |
| `reason.rs` | 409 | 44 | mostly identical, codes differ |
| `id.rs` | 360 | 121 | **SEAM**: closed `Kind` enum |
| `input.rs` | 346 | 146 | **SEAM**: concrete command payloads |
| `time.rs` | 262 | 219 | **SEAM**: minute/slot/day calendar |
| `dev.rs` | 242 | 272 | fixture, rewritten |
| `sim.rs` | 512 | 417 | **SEAM**: names concrete world and slots |
| `replay.rs` | 1,118 | 559 | **SEAM**: generic algorithm, concrete types |
| `pipeline.rs` | 682 | 580 | **SEAM**: closed `SystemSlot` enum |
| `commands.rs` | 717 | 851 | **SEAM**: kernel and game commands in one enum |
| `world.rs` | 878 | 1,084 | **SEAM**: concrete `WorldState` |

**Deleted by Combat Engine at F0, yet listed "Adapt" in its own absorption table** (so it will have to rebuild them): `action`, `effects`, `containment`, `object`, `memory`, `journal`, `activity`. These are the strongest promotion candidates: the same shape is needed twice. **Deleted as Playground-only:** `commitment`, `conversation`, `life`, `meetup`, `population`, `schedule`, `social`, `town`, `worldgen`, plus the tile stack `map`, `occupancy`, `path`, `movement`.

**Combat Engine only (~16,000 lines):** `spatial`, `nav`, `motion`, `vision`, `trace`, `sound`, `volumes`, `cover`, `ballistics`(+system), `wound`, `body`(+system), `soldier`, `belief`, `mind`(+system), `coping`, `morale`, `breaking`, `comms`, `arbitrate`, `action_system`, `sense_system`, `record_system`, `needs`, `casualty`, `detect`, `timeline`, `profile`, `scene`. Candidates for the reverse flow (section 5).

### 2.2 Other crates

| Crate | Overlap with CE | Reading |
|---|---|---|
| `pg-canon` (1,015) | 0 changed | KERNEL, verbatim |
| `pg-host` (1,736) | 6 changed | SERVICE, verbatim |
| `pg-host-os` (526) | 2 changed | SERVICE, verbatim |
| `pg-content` (8,856) | 12 of 17 files 0 changed; `component.rs` rewritten (501) | SERVICE, **but** `gamedata.rs` (2,563 lines, all Playground tables) is still carried unchanged in CE, so the game/engine split of this crate is the first cleanup |
| `pg-api` (736) | 44 changed | SERVICE; the API names differ |
| `pg-persist` (4,797) | parked copy, 6 changed | SERVICE, copied |
| `pg-ui-model` (7,322) | parked copy, 0 changed | SHELL, copied |
| `pg-ai` (3,892) | parked copy, 2 changed | SERVICE (narration/AI), copied |
| `pg-app` (3,389) | parked copy, 14 changed | SHELL, copied |
| `pg-render` (1,916) | parked copy, 22 changed | SHELL, copied |
| `pg-runtime` (9,206) | parked copy, 76 changed | SHELL/runtime, copied |
| `pg-script` (3,954) | parked copy, 218 changed | SERVICE, copied |

About **44,000 lines** (parked crates plus content, canon and host) are already carried by Combat Engine as near-verbatim copies. Those are the lines that will drift apart, which is the case for doing this early (Q4).

---

## 3. The seams (what must open for Combat Engine to be a consumer)

| ID | Seam | Today | Oberon form | Step |
|---|---|---|---|---|
| S1 | Entity kinds | `Kind` enum, 10 variants | `KindId` (number + inline prefix) in a validated `KindSet`, kernel range reserved, id text format unchanged | **X2 done** |
| S2 | Pipeline slots | `Pipeline<G>` in the kernel, `SystemSlot` in `pg-game` | `Slot`/`SlotSet`/`OrderKey` and the runner in the kernel; the game declares its slots and builds their systems | **X2 and X5 done** |
| S3 | World state | `World<G>` in the kernel, `PlaygroundState` in `pg-game` | Kernel world plus the game's state module (tables, canon, hash, schema); per-table and per-row hashes derived from one list of tables | **X4 done** |
| S4 | Commands | `KernelCommand` in the kernel, `Command` (`GenerateTown` etc.) in `pg-game` | Kernel commands plus the game's own type, which applies itself (`GameInput`); input-log format preserved | **X5 done** |
| S5 | Calendar | `Calendar`, `Boundary` and `Cadence` in the kernel, `TimeFlags` (minute, slot, day) in `pg_game::time` | Kernel tick; the game's calendar names its boundaries; a cadence is every N ticks or a named boundary | **X6 done** |
| S6 | Fractional numbers | integers only | Fixed-point `fx` (from `ce-fx`, 797 lines) in the kernel | X5 |
| S7 | Space | tile map | `SpatialQuery` / `Navigation` / `Occupancy` traits; tile and continuous implementations as modules | X5 |
| S8 | Content game tables | `gamedata.rs` in `pg-game`, behind `ob_content::GameTables` | schema machinery and validator in the engine; tables supplied by the game as a type parameter | **X3 done** |
| S9 | Replay | `ReplayLog<G>` and `shadow` in the kernel | replay and shadow verification generic over world and command | **X5 done** |

Also noted, not seams: `pg-game` depends on `ob-content` and `pg-api` (acceptable now that the content crate is split per S8); the hash domain tag is a game-supplied parameter since X4.

---

## 4. Register — `pg-core`

Columns: verdict, Oberon destination (crate prefix `ob-`, ED-009), step.

### 4.1 Kernel and seams

| Module | Lines | Verdict | Destination | Step | Note |
|---|---:|---|---|---|---|
| `canon` (crate) | 1,015 | KERNEL | `ob-canon` | **X1 done** (renamed) | already its own crate |
| `hash` | 133 | KERNEL | `ob-kernel::hash` | **X1 done** | domain tag is a parameter (X4) |
| `rng` | 595 | KERNEL | `ob-kernel::rng` | **X1 done** | stream names registered by the game (X4) |
| `table` | 191 | KERNEL | `ob-kernel::table` | **X1 done** | |
| `read` | 277 | KERNEL | `ob-kernel::read` | **X1 done** | |
| `vectors` | 211 | KERNEL | `ob-kernel::vectors` | **X1 done** | published and pinned test vectors |
| `num` | 221 | KERNEL | `ob-kernel::num` | **X1 done** | `fx` joins at X5 |
| `hooks` | 129 | KERNEL | `ob-kernel::hooks` | **X4 done**, event delivery (`PackHost<G>`) **X5 done** | combiners/clamps/attribution |
| `ext` | 420 | KERNEL | `ob-kernel::ext` | **X4 done** | component store: the game-extension bag, already generic |
| `reason` | 409 | KERNEL | `ob-kernel::reason` | **X5 done** | the game supplies the sentence table (`Sentences`) |
| `events` | 684 | KERNEL | `ob-kernel::event` (the event) + `ob-content::events` (the catalog) + `pg_game::events` (Playground's kinds) | **X5 done** | the catalog needs content schemas, so it is not in the kernel (ED-021) |
| `id` | 360 | SEAM S1 | `ob-kernel::id` | moved in X1, opened in **X2 done** (`KindId`, `KindSet`) | |
| `pipeline` | 682 | SEAM S2 | `ob-kernel::slot` (order rule, slot registry) and `ob-kernel::pipeline` (runner, `System`) + `pg_game::pipeline` (slots) | **X2 done** (slots); **X5 done** (runner) | cadences are `ob-kernel::calendar` (X6) |
| `input` | 346 | SEAM S4 | `ob-kernel::input` + `pg_game::input` (settings) | **X5 done** | |
| `commands` | 717 | SEAM S4 | `ob-kernel::input::KernelCommand` + `pg_game::commands` | **X5 done** | |
| `world` | 878 | SEAM S3 | `ob-kernel::world` + `pg_game::world` | **X4 done** | |
| `replay` | 1,118 | SEAM S9 | `ob-kernel::replay`, `ob-kernel::shadow` | **X5 done** | |
| `sim` | 512 | SEAM | `ob-kernel::sim` | **X5 done** | |
| `time` | 262 | SEAM S5 | `ob-kernel::tick` (clock) and `ob-kernel::calendar` + `pg_game::time` (Playground's calendar) | **X4 done** (clock); **X6 done** (calendar) | |
| `dev` | 242 | FIXTURE | stays with each owner; the kernel tests itself on a toy game of its own | **X5 done** | DF-007 |

### 4.2 Modules (generic version promoted on evidence)

| Module | Lines | Verdict | Evidence | Step |
|---|---:|---|---|---|
| `capacity` | 202 | MODULE → likely KERNEL-adjacent (`ob-body`) | 0 changed; CE extends it with six capacities | X7 |
| `action` (registry) | 589 | MODULE (`ob-actions`) | CE listed it "Adapt", deleted it, rebuilt `action_system` (1,314) | X7 |
| `effects` | 480 | MODULE (`ob-actions`) | closed effect set + preconditions; CE rebuilds the same pattern | X7 |
| `activity` | 947 | split: executor machinery MODULE, scheduling GAME | CE `action_system` is the second instance | X7 |
| `memory` | 227 | MODULE (`ob-mind`) | CE needs combat memory (absorption "Adapt"); heavier `belief`/`mind` exist only in CE | X7 |
| `containment`, `object` | 1,063 + 159 | MODULE (`ob-items`) | CE "Adapt" for gear and attachments | X7 |
| `journal` | 382 | MODULE (`ob-journal`) | CE rebuilt as `timeline` (421) | X7 |
| needs framework (inside `life`) | part of 650 | MODULE (`ob-mind`) | CE `needs.rs` (168) is a second need set | X7 |
| `pawn` (position record) | 604 | MODULE (`ob-agents`) | 3 changed; both games need an actor record | X7 |
| `map`, `occupancy`, `path`, `movement` | 619 + 237 + 1,028 + 396 | MODULE (`ob-space-grid`) | CE replaced these with continuous space; the trait split (S7) comes first | X5 |
| `worldgen` pipeline skeleton | part of 1,029 | MODULE (`ob-gen`) | CE needs a generator with the same staged, per-stage-RNG, validated shape | X7 |
| organism (`docs/proposals/organism-system.md`) | designed, 2B | MODULE (`ob-body`) | CE adopted it and deepened it | with X7 |

### 4.3 Playground game

| Module | Lines | Verdict |
|---|---:|---|
| `schedule` | 1,018 | GAME |
| `commitment` | 343 | GAME |
| `meetup` | 293 | GAME |
| `conversation` | 883 | GAME |
| `social` | 915 | GAME (relationship edge table may be promoted later) |
| `life` (mood, need data, collapse) | 650 | GAME (need framework per 4.2) |
| `population` | 719 | GAME |
| `town` | 346 | GAME |
| `worldgen` stages | ~1,000 | GAME |
| tuned data (`data/base`, `packs/`) | — | GAME |

---

## 5. Register — other crates

| Crate | Lines | Verdict | Destination | Note |
|---|---:|---|---|---|
| `pg-canon` | 1,015 | KERNEL | `ob-canon` | |
| `pg-host` / `pg-host-os` | 1,736 / 526 | SERVICE | `ob-host`, `ob-host-os` | **done (X3)**: storage, secrets, net, clock, dialogs, redaction |
| `pg-api` | 736 | SERVICE | `ob-api` | **done (X7)**: `eng.*` areas are here; `pg.*` stays a Playground namespace (ED-008) |
| `pg-content` | 8,856 | SERVICE + GAME | `ob-content` (schema, packs, validator, settings, strings, diff, report, template, tree, manifest) and `playground` content (`gamedata.rs`, 2,563) | **done (X3)**: split per S8; the game tables are in `pg-core` for now |
| `pg-script` | 3,954 | SERVICE | `ob-script` | **done (X7)**, generic over `ScriptBinding`: the only crate that imports the Luau binding; Playground's binding stays in `pg-script` |
| `pg-persist` | 4,797 | SERVICE | `ob-persist` | **done (X7)**, generic over `Saves`; migrations, fixtures and scenarios stay in `pg-persist` |
| `pg-ai` | 3,892 | SERVICE | `ob-ai` | **done (X3)**, the prompt moved to `pg-runtime` (D-109): provider abstraction and facts guard; both games treat the LLM as narrator only |
| `pg-runtime` | 9,206 | SHELL | `ob-runtime` + `pg-runtime` | **done (X7)**: loop, run states, autosave, keyframes, rewind, shadow check, worker pool, guard and profiler, generic over `LoopGame`; the app controller, dialogue, inspector data, settings, mods, thumbnails and tool registry stay. Budgets and detail levels are DF-094 |
| `pg-ui-model` | 7,322 | SHELL | `ob-ui-model` + `pg-ui-model` | **done (X7)**: widgets, layout, overlay, console and the shared events and effects; screens, inspector, journal and palette stay |
| `pg-render`, `pg-app` | 1,916 / 3,389 | SHELL | stay in the game | renderer is a game choice (ED-010) |
| `pg-worldgen` | 1 (stub) | — | removed | **done (X8)**: it was empty; the generator is `pg_game::worldgen` |
| `pg-cli` (tools) | — | KERNEL tooling + GAME | `ob-cli` + `pg-cli` | **done (X8)** for `selftest`, `rand`, `hash`, `id`, `replay`, `content`, `strings`, `events`, `api` and `ai` (ED-024); the rest is DF-097. The original list. Generic: `check`, `pins`, `bench`, `digest`, `pack`, `schema`, `strings`, `content`, `milestone`; Playground-only: `residents`, `sched`, `worldgen`, `map` |
| `scripts/check_deps.py`, `check_deferrals.py` | — | KERNEL tooling | `oberon/scripts` | dependency allowlist becomes per-workspace |

### 5.1 Reverse flow: Combat Engine material for Oberon

| Item | CE size | Destination | Condition |
|---|---:|---|---|
| `ce-fx` fixed point and geometry | 797 | `ob-kernel::fx` | step X5; also gives Playground a way to model fractions |
| Simulation LOD: tiers, cadence counters, budgets, neutrality golden (`docs/SIMULATION-LOD.md`) | design + `profile.rs` 219 | `ob-kernel` / `ob-runtime` | unscheduled (DF-094); Playground benefits at 200+ pawns |
| `SystemProbe` profiler (derived-only) | in `profile.rs` | `ob-runtime` | Playground's own is there since X7 |
| Belief isolation, comms, `timeline`, bisect-friendly records | `belief` 385, `comms` 252, `timeline` 421 | `ob-mind` / `ob-journal` | when Playground adopts them |
| `spatial` + `nav` + `motion` | 775 + 458 + 509 | `ob-space-continuous` | after the trait split; stays optional |
| Keep/adapt/replace/retire template (`FOUNDATION-ABSORPTION.md`) | doc | reused for the X6 re-base | — |

---

## 6. Proposed workspace and crate map (the X0 proposal)

**As built at X8:** `oberon/` and `playground/` side by side at the root of this repository, with no `games/` level while there is one game; no `ob-` modules (DF-079). The moving out is X9.

```
oberon/                       (ob- prefix is proposed, ED-009)
  ob-canon  ob-kernel  ob-host  ob-host-os  ob-api  ob-content  ob-script  ob-persist  ob-ai
  ob-runtime            (shell, later)      ob-ui-model (later)
  modules: ob-actions ob-mind ob-items ob-agents ob-journal ob-body ob-space-grid ob-gen   (X5-X7)
games/
  playground/  (pg-core becomes game logic on ob-kernel; pg-app, pg-render, pg-cli plug-in)
  combat-engine/ (ce-core combat logic on ob-kernel)
```

During X1-X5 everything stays in the Playground workspace as crates; the physical move to a separate repo is X8.

Dependency rule (extends `check_deps.py`): kernel depends on nothing in the workspace except `ob-canon`; modules depend on the kernel and declared modules only; **an Oberon crate never depends on a game crate**; `mlua` only in `ob-script`; `wgpu`/`winit`/`egui` only in shells.

---

## 7. Method (how the numbers were produced)

For each file in `Playground/crates/pg-<x>/src` also present at the same relative path in `Combat Engine/crates/ce-<x>/src`: normalise `pg_`/`pg-`/`Pg*`/`\bpg\b` to the `ce` form, strip CR, `diff`, count differing lines (`^[<>]`). Absent files are listed as deleted; CE-only files are listed as new. Parked crates were compared against `Combat Engine/parked/ce-*`. Source baseline: Playground `a80562e`; Combat Engine `FORK-BASELINE.md`. Re-run before X3 and X6, since both trees move.

---

## 8. Open items for the register review

1. ~~Confirm the crate prefix `ob-`~~ confirmed 2026-11-06 (ED-009).
2. Confirm `capacity` goes in `ob-body` or the kernel. It is read by movement, scheduling, conversation and actions in Playground, and by the whole combat stack; a "body-less" game would define capacities directly. Leaning: `ob-body`, with the capacity registry itself in the kernel.
3. ~~Decide whether `ext` (pack component store) is also the home for *game* components~~ settled at X4 (ED-020): `ext` is for packs; a game's own data is typed tables in its state module.
4. ~~Decide whether `reason`/`events` catalogs live in the kernel with game data registered, or per-module.~~ settled at X5 (ED-021): engine machinery, the game's data; the event catalog is in `ob-content`.
5. ~~`pg-content` split plan (S8)~~ settled at X3 (ED-019): every table stays with the game until a second game wants one (ED-004). Was: list `gamedata.rs` tables that are generic (`NeedDef`, `MemoryParams`, `Penalty`) versus Playground-only (`OccupationDef`, `LineSet`, `WorldgenParams`).
6. ~~Mod API naming in `pg-api`~~ settled 2026-12-09: engine areas are `eng.*`, `pg.*` stays Playground's (D-097, ED-008).
7. Transformation is out of scope (DF-073). Nothing in this register reserves a slot for it beyond the open `KindId` and module registry.

9. X1 found a tenth seam: `rng::Stream` names Playground's built-in streams (`worldgen.*`, `sched.*`, `social.*`, `path.*`, `dev.*`). Closed at X4: streams are registered per game (`StreamSet`); the kernel keeps the `Raw`, `Event` and `Pack` forms.
