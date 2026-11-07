# Proposal: from Playground's core to a reusable simulation engine

**Status:** direction accepted 2026-11-06 as D-092 (engine name: **Oberon**). Answers to Q1-Q7 are in §10 and §7.5. No code has moved.
**Written:** 2026-11-06. **Inputs:** `chimera-core` (docs + `core/`), `Combat Engine` (docs + `crates/ce-core`), Playground `pg-core` as of `a80562e`.
**Engine name:** Oberon (D-092). Sections below still say "the engine"; crate prefix `eng-` is a placeholder for the final prefix, to be fixed before X1.

---

## 0. The short version

1. **The problem you solved in Chimera is already happening in Rust.** Combat Engine did not *use* Playground's core; it *copied* it (`FORK-BASELINE.md`: copied at `a80562e`, `pg-` renamed `ce-`, about 60% deleted, the rest rewritten). That is the same shape as Lost in New and Synthesis keeping frozen local copies of Chrysalis's core (`CONSUMERS.md`: 44 and 47 shared files). Every bug fix to hashing, RNG, replay or persistence now has to be made twice.
2. **The fork gives us hard evidence of what the engine is.** Diffing `pg-core` against `ce-core` after normalising the prefix: `hash.rs` has **0** changed lines, `rng.rs` 2, `hooks.rs` 2, `ext.rs` 7, `table.rs` 8 (of 191). Those, plus `canon`, `host`, the event/reason catalogs, the pack loader, the script sandbox and the dev tooling, are the engine kernel. They are already written and already proven by two consumers.
3. **The seams that forced the fork are specific and few.** Closed `Kind` enum, closed `SystemSlot` enum, concrete `WorldState`, a fixed minute-based `Clock`, a tile `Map`, a `Command` enum that contains `GenerateTown`, integer-only numerics with no fixed-point layer. Fix those seven and Combat Engine becomes a consumer instead of a fork. They are mostly mechanical; none require a new idea.
4. **Recommendation:** extract by *promotion on evidence* (Chimera's own boundary test, ED-020: "engine-owned if a second unrelated premise would want it"), keep every Playground golden hash byte-identical through the refactor, and let Combat Engine be the second consumer that validates each step. Do **not** build the speculative breadth of Chimera's feature catalog first; Chimera's `ENGINE-ROADMAP.md` still has every `E0–E7` box unchecked, and that is the cautionary half of the lesson.

---

## 1. Lessons from Chimera that transfer

| Chimera lesson | Source | What it means here |
|---|---|---|
| Forks drift; copies become unmergeable | `CONSUMERS.md`, `OWNERSHIP.md` | One owner repo for the kernel. Consumers depend on it; nobody edits a copy. |
| Configure → add to the game → upstream, in that order | ED-006, `OWNERSHIP.md` | Adopt verbatim as the rule for kernel changes. |
| A drift gate in every consumer | `core:drift` | Rust equivalent: pinned git dependency (rev or tag) plus a CI check that no vendored kernel source differs. See §7. |
| No stranded fixes | ED-022 | A fix found in Combat Engine lands in the engine first. |
| Engine owns the general mechanism, game owns the premise; the test is "would a second unrelated premise want this?" | ED-020, `ENGINE-VS-GAME.md` §1 | The classification rule for every `pg-core` module (§2). |
| Seams, not features: config, slot, extension bag, pack, capability | ED-023 | The seven fixes in §3 are exactly these. |
| The base game is itself a pack on the same API | roadmap thesis ("Proof") | Playground becomes a consumer of its own engine. If Playground needs a back door, the API is wrong. |
| Feature graph with `depends`/`conflicts` and capability tokens | `FEATURE-GRAPH.md` | Good idea; the Rust-native form is mostly Cargo crates and features (compile-time), with a thin runtime registry for validation and reporting. Do not copy the TS descriptor system wholesale (§4.6). |
| Completion before expansion | ED-043 | Don't build colony/region/world scale speculatively. Build what two consumers use. |
| Scenario files as acceptance tests, emergence monitor, story digest | ED-036–038 | Playground already has scenarios, digests and `pg check`; promote them into the engine tooling. |
| Roadmap breadth outran execution | all `E` boxes unchecked | Cap the first engine release at what Playground + Combat Engine already prove. |

One lesson Chimera did not need but we do: Chimera's extraction was "verbatim, behaviour unchanged." Ours must be too: **the refactor is hash-neutral.** Every golden, digest and scenario in Playground stays identical. If a re-pin is needed, the step was not a pure extraction.

---

## 2. Seam audit: where `pg-core` is game-shaped today

`pg-core` is 27,045 lines. `forbid(unsafe)`, no floats, no clocks, no VM dependency: the discipline is already engine-grade. The coupling is structural:

| # | Seam | Evidence in code | What Combat Engine had to do | Fix |
|---|---|---|---|---|
| S1 | **Entity kinds are a closed enum** | `id.rs`: `Kind` = Map, Pawn, Household, Object, Plot, Building, Commitment, Reservation, Conversation, Memory | Rewrote `id.rs` (121 changed lines) | `Kind` becomes an open registered id (`KindId(u16)`), kernel reserves a range, modules/games register theirs. Id format and hashing unchanged. |
| S2 | **Pipeline slots are a closed enum** | `pipeline.rs`: `SystemSlot` 13 variants (`Needs`, `Mood`, `DayPlanner`…), `ALL: [SystemSlot; 13]` | Rewrote to 15 combat slots | Slots become named, ordered registrations: `(slot name, order key)`. Packs already attach `Before`/`After` a named slot; this just opens the base list. |
| S3 | **`WorldState` is one concrete struct** | `world.rs`: `maps`, `pawns`, `households`, `relationships`, `ledger` … hard-coded; `table_hashes()` enumerates them | Replaced the table set entirely | Split into a **kernel world** (meta, clock, id counters, rng counters, ext store, event/journal) plus **domain state** supplied by the game through a trait (§4.1). Per-table and per-row hashing stay, driven by registration. |
| S4 | **`Command` enum mixes kernel and game** | `commands.rs`: `GenerateTown { w, h, water, residents, tone }` sits beside dev/kernel commands | Replaced the verb set | Kernel commands (advance, save marker, dev) stay; domain commands are registered by the game and routed to its handler. Input log format stays. |
| S5 | **Time is a minute/slot/day calendar** | `time.rs`: `TICKS_PER_GAME_MINUTE = 10`, `TimeFlags {minute, slot, new_day}`, `Cadence::{Tick,Minute,Slot,Day}` | Replaced by a 100 Hz step clock (D-006) | Kernel owns the **tick** and a cadence mechanism (`Every(n)`, boundary flags from a game-supplied `Calendar` trait). The minute/slot/day calendar becomes Playground's `Calendar`. |
| S6 | **Numerics: integers only** | `num.rs` (221 lines); no fixed-point layer | Added `ce-fx` (797 lines) from scratch, D-002 | Ship `fx` in the engine as the sanctioned fractional type (it is already written and tested in CE). |
| S7 | **Space is a tile map** | `map.rs`, `occupancy.rs`, `path.rs`, `movement/` | Replaced with continuous space | Not a kernel concern. Space becomes a **module family** (tile grid, continuous), chosen by the game (§4.2). |

Smaller couplings found along the way:

- `pg-core` depends on `pg-content` and `pg-api`, so the kernel is not standalone. Content schemas and the pack manifest are engine concerns, but their *game tables* (needs, occupations, mood rules) are not. They must be split in `pg-content`.
- `replay.rs` diverged by 559 of 1,118 lines because it names concrete commands and world types. It becomes generic over `World` and `Command`.
- Combat Engine's hash domain string is still `"pg-rows-v1"` (`ce-core/src/hash.rs:70`): a small symptom of the copy approach. The engine should take a per-game domain tag as a parameter.
- The crate dependency rules (`scripts/check_deps.py`) are a good seed for the engine's layering lint.

### Module classification (the ED-020 test applied to `pg-core`)

| Verdict | Modules |
|---|---|
| **Kernel** (any premise wants it) | `canon`, `hash`, `rng`, `table`, `id` (generalised), `time` (tick + cadence), `pipeline` (generalised), `sim` (driver), `replay`, `input`, `read`, `reason`, `events`, `journal`, `hooks`, `ext`, `dev`, `vectors`, `num`, `effects`/`action` (closed-effect pattern, registry) |
| **Domain modules** (reusable by several games, optional) | `capacity`, `containment`, `object` (templates + resolution), `memory`, needs/mood *framework*, organism (proposal), tile `map`/`occupancy`/`path`, worldgen pipeline |
| **Playground game** | `pawn` specifics, `schedule`, `commitment`, `meetup`, `life`, `population`, `town`, `social`, `conversation`, town worldgen, its tuned data |

Several "domain" rows are the ones Combat Engine already adapted rather than discarded: `capacity` (kept and extended), needs, memory, social, organism, containment. Those adaptations are the specification of what the *generic* version must look like.

---

## 3. Target shape

Three layers, enforced by crate boundaries and `check_deps.py` rules:

```
GAME            playground/            combat-engine/            (future games)
(premise)       content, config, premise systems, UI, tuned data
                     │                        │
DOMAIN          eng-body (capacity, organism)  eng-space-grid  eng-space-2d (continuous)
MODULES         eng-mind (needs, affect, memory, belief)   eng-items (containment, objects)
(optional)      eng-agents (pawn/actor record)   eng-gen (worldgen pipeline, validators)
                     │
KERNEL          eng-kernel   canon · hash · rng · table · id · tick/cadence · pipeline
(mandatory)                   sim driver · replay/input log · events/reasons · hooks · ext
                              fx (fixed point) · effects/commands registry · save/migrate hooks
SERVICES        eng-host / host-os   eng-persist   eng-script (Luau sandbox, ScriptVm)
(optional)      eng-content (schemas, packs, validator)   eng-api (mod API as data)
SHELLS          eng-runtime (loop, budgets)  eng-render  eng-ui-model  eng-cli (pg/ce share one tool)
```

Rules, all carried from Playground's existing ones plus Chimera's:

- The kernel stays `forbid(unsafe)`, float-free, clock-free, VM-free, with `unwrap`/indexing denied on data-derived values.
- A module may depend on the kernel and on other modules it declares; **a module never depends on a game**. A game never edits an engine crate.
- Nothing but the engine's apply path writes world state; scripts and AI emit typed, validated requests (unchanged).
- `ScriptVm` stays the only door to Luau.
- The engine is versioned with semver and tags; games pin tags.

---

## 4. What a "robust engine that can power anything" needs

Grouped by whether it is kernel work, a module, or tooling. **CE** marks a requirement Combat Engine already demonstrates; **PG** marks one Playground already has.

### 4.1 World and state model (kernel)

- **Composable world.** A `World` is kernel state + a set of registered **state modules**, each owning tables, hashing, canonical form, schema version and migration. `table_hashes()` and `row_hashes()` are assembled from registrations, so the existing bisect-to-first-differing-row tooling works for any game. **PG, CE**
- **Open entity kinds and ids** (S1) with a reserved kernel range and per-game registration.
- **Storage choice per table.** Today `Table<T>` is a canonical ordered table. High-churn entities (Combat Engine's projectiles: ~120 live at 4v4, ~600 at 12v12, ceiling ~2,000) may need slab/arena storage and spatial-sorted iteration. Keep determinism through ordered iteration by id, allow a second storage backend behind the same trait. **CE**
- **Derived state declared as derived.** Playground and CE both keep "never hashed" side maps (`perception`, `nav`, `unheard`). Make "derived, rebuilt from authoritative state, excluded from hash, verified by a rebuild test" a first-class kernel concept, as Chimera's A7 does. **PG, CE**
- **Save/load and migration** driven by module-registered schema versions, with `restore` tests generated from the registration. **PG**

### 4.2 Time, scheduling and scale (kernel)

- **Tick as the only primitive.** Calendars (minute/slot/day for Playground, 100 Hz steps for CE, turns for a turn-based game) are plug-ins that produce boundary flags. **PG, CE**
- **Cadence and LOD.** Combat Engine's `SIMULATION-LOD.md` (Full/Near/Idle/Dormant tiers with hysteresis, cadence counters on the sim clock rather than wall time, a neutrality golden comparing full-rate vs tiered runs) is generic. Promote tiers and cadence counters to the kernel; Playground gets them for free for large towns (`S-061` already measured 10/50/200 pawns). **CE**
- **Budgets and back-pressure.** `Budgets { decision, path, trace, ballistics }` with deterministic deferral in id order is generic; the names are the game's. **CE**
- **Parallelism.** `DEF-011` in CE and Playground's `BatchExecutor` for pathing both point at the same need: deterministic data-parallel stages with a proof (golden equal at any thread count). Design the slot model so a slot can declare "parallel-safe over disjoint entity sets, merge in id order". Do not implement before a measurement asks for it.
- **Interpolation/presentation clock** separate from the sim clock (snapshot swap via `Arc`, already in both blueprints). **PG, CE**

### 4.3 Numerics and space (kernel + modules)

- `fx`: fixed-point scalar, vectors, angles, rects, segments, with checked/saturating ops and documented rounding. Already built in CE. **CE**
- Deterministic transcendental approximations (sin/cos/atan2/sqrt) as tables or integer algorithms, with cross-OS goldens.
- Space as **modules** behind small traits: `SpatialQuery` (nearest, range, ray/segment sweep), `Navigation` (path request/result with an expansion cap), `Occupancy`. Implementations: tile grid with A* (Playground), continuous with visibility-graph + steering (CE), and later graph-based/abstract (a world-map or a card game's zones). **PG, CE**
- Spatial indices stay derived (CE D-003: "cells are an index, never a rule").

### 4.4 Agents, body and mind (modules)

These are where Combat Engine and Playground overlap most, and where a shared module pays off.

- **Actor record** (today `Pawn`/`Soldier`): id, name, position handle, component bag. Move shared skeleton to `eng-agents`; premise fields come from extension components (the `ext` store already exists for this).
- **Capacities as the only body→behaviour interface.** Already the rule in both. Combat Engine extended it with aiming, sight, hearing, locomotion, manipulation, speaking. The generic version is a registry of capacity ids with producers (body) and consumers (everything else). **PG, CE**
- **Organism/body** (Playground's `organism-system.md` proposal, which CE adopted and deepened with ballistic trauma): vitals, parts, organs, effects → capacities. Make it the module both build on; wound sources are game data. **PG, CE**
- **Needs** as a generic decay/restore framework: Playground uses hunger/sleep/social, CE uses hydration/stamina/alertness (D-018). **PG, CE**
- **Affect, appraisal, coping, memory with salience and decay, belief vs truth.** CE designed these from Chrysalis (`MIND-MODEL.md`); Playground has simpler `mood`/`memory`. The superset is one `eng-mind` with a lighter and a heavier configuration. **PG, CE**
- **Decision framework.** Utility scoring with considerations, candidate arbitration, a per-tick decision budget, and reason codes on every choice. Playground's scheduler and CE's `arbitrate` are two instances of "score candidates, pick one, record why." Provide the loop and recording; keep the scorers game-side or data-defined. **PG, CE**
- **Relationships/bonds** as a generic weighted-edge table with diminishing-returns updates. **PG, CE**
- **Belief isolation lint:** CE's rule that decision code reads a belief view, never true state. Offer it as an opt-in module contract with a test harness. **CE**

### 4.5 Actions, effects and rules (kernel)

- **Closed effect vocabulary + action registry** (Playground `effects`, D-086), extensible by registration and by pack. Effects are the only way actions change state. **PG, CE**
- **Preconditions/permissions as data**, so mods and tools can reason about them. **PG**
- **Event spine:** registered event kinds with severity, a `causes` chain to the causal root (Chimera's F1/F2), journal built from events. **PG, CE**
- **Reason codes** with source and typed params, plus a sentence table and lint (CE says "the core of the observability product"). **PG, CE**
- **Hooks:** bounded value-nudge points with declared combiners and clamps, attributed to source; hard rules un-hookable. **PG, CE**

### 4.6 Modularity and composition

- **Compile-time:** Cargo crates and features are the primary modularity mechanism. A game that doesn't want `eng-mind` doesn't link it.
- **Run-time:** a small **module registry** where each module declares `id`, `depends`, `provides` (capability ids), `slots`, `tables`, `event kinds`, `settings`, `data tables it reads`. Used for: dependency resolution, a `modules report` command, the validator's "is this data needed" check, mod load-time capability checks. This is Chimera's `FeatureDescriptor`, trimmed to what the validator and mod loader will actually read. Add `conflicts`/`recommends` only when a real swap point appears (two body models, two space models).
- **Presets** are just a game's manifest (`modules: [...]`), not an engine feature, until a second game wants to share one.
- **Config is total** (Chimera ED-010): every premise-varying number is a validated, frozen setting with a default equal to current behaviour. Playground's `WorldSettings` and Appendix C data-driven settings already point this way.

### 4.7 Content, packs and scripting (services)

- Pack manifest, dependency-first deterministic load, deep-merge by id, conflict report, content refs recorded on the world. **PG** (`pg-content`)
- Split `pg-content` into **schema machinery + validator** (engine) and **game tables** (game). CE already did this by hand ("life-sim data tables deleted, weapon/armor/wound/doctrine schemas added"). **PG, CE**
- Luau sandbox: capability model, fuel + memory metering, quarantine, API versioning, `ScriptVm` boundary. Already engine-shaped. The mod API (`pg.*` namespace) becomes `eng.*` for kernel/module APIs plus a per-game namespace registered by the game. **PG**
- Mod API as *generated* data (types, docs, `since`/`deprecated`) so each game's reference stays in step. **PG** (`pg-api`)
- Hostile-pack corpus and VM-reload determinism variant as shared tests. **PG**

### 4.8 Determinism, testing and tooling (the product's real moat)

Both projects already treat these as features; they should be the engine's headline:

- State hash with per-table/per-row localisation, replay with input log, keyframes, shadow verification, bisect. **PG, CE**
- Golden/pin management (`pg pins`), scenario files, story digests, soak tests with bounds, `pg check --full`, `pg milestone`, benchmarks. **PG, CE**
- Emergence/dead-wiring detection (Chimera ED-038; Playground has partial equivalents via digests and coverage). **Chimera**
- Cross-OS CI (Windows, macOS, Linux hashes identical). **PG**
- Fuzzing of manifests, saves, imports, script boundary (Chimera E7). New.
- A **neutrality test harness** for any optimisation that changes cadence/LOD/threading: run both ways, require equal hashes for a window. **CE**
- Profiler (`SystemProbe`, CE D-033): derived-only, never hashed. **CE**
- One CLI shared by all games (`eng` with game plug-in subcommands) instead of `pg-cli` and `ce-cli` diverging. **PG, CE**

### 4.9 Presentation and shells (services, optional)

- Immutable snapshot per frame (Arc swap), render input derived from snapshot only. **PG, CE**
- Reusable shell: window loop, widget model, theme, dev overlay, console, text-only inspector. CE kept Playground's shell behind a `legacy-ui` feature and parked `ce-render`, `ce-app` etc. until later phases, so the shell is currently the *least* shared piece. Treat it as a separate extraction after the kernel.
- Renderer is not an engine concern in v1 (Chimera's non-goal "no general-purpose 3D engine; a consumer owns its renderer"). Provide render-input contracts and a reference 2D pixel renderer; let games replace it.
- AI/LLM adapters: provider abstraction, compact payloads, facts guard, deterministic offline fallback, keys never in logs/saves (existing rule, `redact()`). Both projects agree the LLM is a narrator/dialogue source only. **PG, CE**

### 4.10 Things a "can power anything" engine would eventually want that neither project has yet

Listed so the design leaves room (Chimera's "frontier" category); none are v1.

- Turn-based / discrete-event scheduling (calendar = turns; the tick model must not assume real-time).
- Multi-scale simulation: strategic layer over tactical (CE's 12v12 → campaign), simulation LOD at the *world* level.
- Networking/multiplayer via lockstep, which determinism and input logs make nearly free in principle; reserve the hooks (input stamping, desync detection via row hashes).
- Procedural generation framework: staged pipeline with validators and measurable brief conformance (Playground §12 and CE D-013 both have it; share the pipeline, not the stages).
- Save-compatible content versioning/migration tooling for long-lived worlds.
- Editor/authoring (Chimera's E6 suite): schema descriptors that drive forms, docs and validation. Worth planning schemas so that this is possible, not building the suite.

---

## 5. Combat Engine as the stress test

It stresses the kernel in ways Playground never will. If the engine handles both, it is probably general enough.

| Requirement | Playground | Combat Engine | Engine implication |
|---|---|---|---|
| Tick rate | game-minute calendar, 10 ticks/min | 100 Hz, 10 ms steps, pausable 0.25×–4× | Tick primitive + pluggable calendar |
| Space | tile grid | continuous fixed-point, no grid in authority | `fx` + space traits |
| Entity churn | low (residents, objects) | high (rounds, wounds, traces) | storage backends, id allocation cost |
| Per-tick budget | generous | ≤2 ms (4v4), ≤8 ms (12v12) | budgets, LOD tiers, profiler in kernel |
| Cadence | minute/slot/day | per-subsystem cadence counters by tier | cadence is a kernel concept |
| Soft real-time + snapshots | yes | yes, with interpolation | shared runtime loop |
| Decision model | schedule + utility | appraisal → affect → coping → arbitration with belief isolation | shared decision loop, different scorers |
| Observability | digests, reasons, journal | reason codes, belief snapshots, after-action report, bisect | shared; CE pushes it further |
| Modding | packs + Luau | packs + Luau (doctrine, considerations) | unchanged |
| Data | needs/occupations | weapons/armor/wounds/doctrine | schema machinery shared, tables game-owned |

Where Combat Engine currently contains reusable material that should flow *back* into the engine (this is the reverse of fork-and-forget):

- `ce-fx` (fixed point and geometry)
- `SIMULATION-LOD.md` tiers/budgets/neutrality golden
- `SystemProbe` profiler
- generic parts of `belief`, `comms`, `casualty`/`wound` (organism evolution), `trace`
- the "retired code is removed in Phase 0" discipline and `FOUNDATION-ABSORPTION.md` format (keep/adapt/replace/retire table), which is a ready-made template for classifying `pg-core`

---

## 6. Other premises worth sanity-checking the design against

Not to build, only to test the seams on paper before locking them:

1. **Turn-based tactics / roguelike.** Catches real-time assumptions in tick, input log, and pipeline.
2. **Colony/settlement** (RimWorld shape; Playground's own "society" expansion). Same module set as Playground with larger scale; tests LOD and budgets without new concepts.
3. **The Chimera/Chrysalis transformation sim**, ported as a design (not code): a body-heavy, mind-heavy, single-subject game. Tests that `eng-body` and `eng-mind` are not life-sim- or combat-shaped. Note CE's absorption table already calls Chrysalis a *design* source, not a code source.
4. **Pure data/economy sim** with no agents or space. Tests that the kernel really works with only registered tables and systems.

If a premise cannot be expressed as "register state modules, systems, commands, kinds, calendar" the seam is wrong.

---

## 7. How to do it without repeating the fork problem

### 7.1 Repository and consumption

Three options (decision Q2):

- **A. Cargo workspace inside `Game Projects/`, engine in its own repo, games consume by git dependency pinned to a tag.** Closest to Chimera's submodule model; Cargo handles it natively (`eng-kernel = { git = "...", tag = "v0.3.0" }`). Local development with a `[patch]` override or a path dependency in a dev workspace.
- **B. One monorepo with `engine/` and `games/*`.** Easiest refactoring and atomic changes, no pin management; but games share a CI and release cadence, and CE's separate repo (`combat-engine`, D-032) already exists.
- **C. Keep forking.** What exists; the thing to avoid.

My recommendation: **A once the kernel has stabilised, B while extracting.** Do the extraction in a single workspace so each step is one atomic commit with all goldens green, then split the engine crates into their own repo and have both games pin a tag. This avoids the version-skew pain during the churn phase.

### 7.2 Ownership rules (Chimera's, adapted)

1. The engine repo is the only place an engine crate changes.
2. Order of preference: configure → add to the game → upstream.
3. A game may carry a local patch only with an `UPSTREAM.md` row naming the engine file and decision, and a target version.
4. Drift gate in each game's CI: engine crates resolve to the pinned tag and none are vendored/modified.
5. `ENGINE-VS-GAME.md` equivalent: a register of every module with verdict and the consumers that use it. Seed it from §2 above.
6. Engine decisions get their own log (`ED-nnn`); Playground's `D-nnn` keeps game decisions.

### 7.3 Extraction order (hash-neutral at every step)

Playground is in Stage 2 (2.5 done, 2.6 modding API 0.2 next). Extraction should not stall it, and 2.6/2.7 (modding API 0.2, cookbook pack adding an action and a system) interact with S2 directly: *a pack registering a system into an open slot list is exactly the engine seam.* Suggested milestones, each its own tagged commit set, each ending with `pg check --full` unchanged:

| Step | Work | Proves |
|---|---|---|
| X0 | **Classification pass.** Write the register (`ENGINE-VS-GAME` equivalent) for `pg-core` and `pg-content`; mark kernel/domain/game per module. Doc only. | Agreement on the boundary before code moves |
| X1 | **Carve crates in place.** Move kernel modules (`canon`, `hash`, `rng`, `table`, `read`, `vectors`, `hooks`, `ext`, `reason`, `events` catalog machinery) into `eng-kernel` inside the Playground workspace. `pg-core` re-exports. No behaviour change. | Hash-neutral extraction works |
| X2 | **Open ids and slots (S1, S2).** `KindId` and slot registry. Playground registers its 10 kinds and 13 slots. | Closed enums gone, goldens unchanged |
| X3 | **Composable world (S3) and generic replay/commands (S4).** `World` trait + registered state modules; `Command` split; replay generic. Playground's `WorldState` becomes a game module set. | The big one; save format unchanged or migrated with a bump |
| X4 | **Tick/cadence/calendar (S5).** Kernel tick + `Calendar` trait; Playground supplies the minute/slot/day calendar. Add cadence counters + budgets. | Combat Engine's 100 Hz is expressible |
| X5 | **Adopt `fx` and the space traits (S6, S7).** Move `ce-fx` in; define `SpatialQuery`/`Navigation`; Playground's tile map implements them. | Both spaces fit |
| X6 | **Re-base Combat Engine.** Replace `ce-core`'s copied kernel files with engine dependencies; reduce `ce-core` to combat modules. Reconcile the F0 deletions list with the register. | The second consumer; the fork is closed |
| X7 | **Promote the proven modules** (`capacity`, organism, needs framework, decision loop, LOD/budget, profiler) one at a time, each only when both games use it. | Evidence-based promotion |
| X8 | **Split repo, semver, drift gates, shared CLI.** | Release engineering |

Steps X1–X2 are cheap and low-risk, and can start immediately after the register. X3–X4 are where risk lives. X6 is the payoff and should be pulled forward as soon as X4 lands, since CE is early (F0, awaiting gate acceptance), so its re-base cost grows with every phase it completes on the copy.

### 7.4 Timing against Combat Engine

CE's `DEF-016` parks `ce-runtime`, `ce-persist`, `ce-script`, `ce-narrate`, `ce-render`, `ce-app` and `ce-ui-model` until Phases 2–8. Those are the crates it will fork-and-adapt next, which is the moment to avoid: **if the engine extraction lands before CE un-parks them, they un-park as engine consumers instead of copies.** That is the strongest argument for doing X0–X4 soon.

---

## 8. Risks and anti-goals

- **Over-generalisation.** Generalising with only one consumer produces guesses; with two it produces facts. Anything only one game uses stays in that game (Chimera's boundary test). The register must say who uses what.
- **Performance cost of indirection.** Open slot lists and registered tables must not slow the hot loop; CE's budget is 2 ms per 4v4 step. Use enum-indexed dense arrays built at registration, not string lookups per tick. Benchmark each step with `pg bench`.
- **Hash drift while refactoring.** Mitigation: hash-neutrality as an acceptance criterion; per-table hashes already localise breakage.
- **Spec churn.** The Blueprint (v3.21), Design Doc and Roadmap are binding. This extraction changes the Blueprint's crate layout, §4.5 world shape, §6 loop and §23 API naming, so it needs decisions in `DECISIONS.md` and a version bump before X1 (per CLAUDE.md: if code and spec disagree, resolve it first).
- **Stalling Playground.** Time-box each X step; keep Playground's Stage-2 roadmap moving; only X0 blocks nothing.
- **Chimera's trap: breadth without execution.** Do not import the feature catalog (297 lines of candidate features) as a plan.
- **Naming/identity.** An engine with `pg_` types everywhere is confusing; renaming is mechanical but wide. Decide the name before X1.
- **Scripting API stability.** Renaming `pg.*` to `eng.*` breaks packs; keep `pg` as a game namespace alias through API 0.x.

---

## 9. Things this does *not* try to do

- Merge the TypeScript Chimera engine with the Rust one. They share ideas and docs, not code; CE's own absorption table reaches the same conclusion. (See Q1/Q3.)
- Build the authoring suite, marketplace, or out-of-process script host (Chimera E6/E7). Keep schemas descriptor-friendly so they stay possible.
- Provide a 3D renderer.
- Break Playground saves or goldens during extraction without an explicit versioned decision.

---

## 10. Decisions needed from you

| # | Question | My recommendation |
|---|---|---|
| Q1 | **Name and identity.** Is the Rust engine a successor to TS Chimera, a sibling with a different name, or does TS Chimera remain a separate product that only shares design docs? | Treat the Rust engine as a *separate product* with its own name and `ED` log, and port Chimera's design docs (register format, feature graph, ownership rules) rather than code. Pick the name before X1. |
| Q2 | **Repo shape** (§7.1). | Monorepo workspace while extracting (X0–X5), then split to its own repo with tagged pins when stable (X8). |
| Q3 | **How far should the Chimera/Chrysalis transformation model go into the engine?** Body-transformation (genomes, morph, phases) is Chimera's signature but is a large domain. | Not in the first engine release. Keep `eng-body` to capacities/organism; leave transformation as a future module/game so the engine doesn't inherit a TS-era scope. |
| Q4 | **Re-base Combat Engine soon?** | Yes: X6 right after X4, before CE un-parks the shell/runtime crates. |
| Q5 | **Does this go ahead of Playground Stage 2.6+?** | Interleave: X0 now (docs only), X1–X2 beside 2.6 (they are the same seam), pause for the Stage 2 gate, then X3–X6. |
| Q6 | **Mod API naming** (`pg.*` vs `eng.*`+game namespace). | `eng.*` for engine areas, `pg.*` retained as the Playground namespace; version-bumped as API 0.2. |
| Q7 | **Shared CLI and tooling** in the engine from the start? | Yes; `pg-cli` and `ce-cli` diverging is the same failure mode in miniature. |

---

## 11. Immediate next steps if you approve

1. Decide Q1, Q2, Q5.
2. I write X0: `docs/ENGINE-VS-GAME.md` (module register) for `pg-core` + `pg-content`, seeded from §2, cross-referenced to CE's `FOUNDATION-ABSORPTION.md`; record `D-092` (engine direction), add `S-074` to `SUGGESTIONS.md`, update `TODO.md`.
3. Spike X1 on a branch (move `hash`, `rng`, `table`, `canon` into `eng-kernel`, re-export from `pg-core`) to confirm hash-neutrality and measure build/bench impact before committing to X2+.
4. Diff the remaining shared files with CE (done here for 9 files; `events`, `reason`, `capacity`, `pawn`, `needs`, `memory` still to compare) to complete the register with measured reuse, not impressions.

---

## 12. Decisions recorded (2026-11-06, D-092)

| # | Answer |
|---|---|
| Q1 | The Rust engine is its own product, **Oberon**. Playground was the learning ground for the Chrysalis transformation engine; Oberon collects those lessons into the core behind Playground. Own `ED-nnn` log. |
| Q2 | Yes: one workspace while extracting, own repo with tagged pins later. |
| Q3 | Transformation is not a priority. Parked indefinitely as **DF-073**; the user decides later if it is added in full. |
| Q4 | Yes: re-base Combat Engine after X4. |
| Q5 | Interleave smartly, see §7.5. |
| Q6 | Yes: `eng.*` plus `pg.*`. |
| Q7 | Yes: one shared CLI. |

## 7.5 Interleaving with Playground's Stage 2 (agreed approach)

Principle: do extraction work only where it is the *same change* Stage 2 needs anyway, and keep each step hash-neutral so Stage 2 re-pins stay attributable to Stage 2.

| When | Playground work | Oberon work | Why together |
|---|---|---|---|
| Now | 2.5 done | **X0** register (docs only); Blueprint bump and decision for the crate layout | Nothing to collide with |
| Before 2.6 | none | **X1** carve kernel crates in place (`canon`, `hash`, `rng`, `table`, `read`, `vectors`, `hooks`, `ext`), re-exported by `pg-core` | Pure moves; keeps 2.6's diff clean |
| 2.6 | modding API 0.2: `pg.actions.register`, built-in Event slot (DF-004) | **X2** open `KindId` and slot registry | A pack-registered system needs open slots; this is one seam, built once. `eng.*` naming lands here (Q6) |
| 2.7 | cookbook pack with an action and a system | verify the pack goes through the open registry | Acceptance for X2 |
| 2.8 gate | Stage 2 gate | gate report includes Oberon register status; deferral walk covers DF-073 and new extraction DFs | One gate, one review |
| After 2.8 | Stage 3 planning | **X3** composable world and generic replay/commands, **X4** tick/calendar/cadence, then **X6** re-base Combat Engine | The risky steps get a quiet Playground and a fresh tag to roll back to |
| Later | Stage 3+ | X5, X7, X8 as Combat Engine and Playground each need them | Promotion on evidence |

If Stage 2 slips, X3 onward slips with it; nothing in X0-X2 is allowed to delay a Stage 2 milestone by more than a day.
