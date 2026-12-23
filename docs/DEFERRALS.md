# Deferrals and stubs

Everything we have chosen **not** to build yet, and everything in the code that is a stand-in for something real.
Deferral discipline: nothing is postponed in conversation only. If it is not built, it is on this page.

## Rules

1. **Same-day entry.** The day something is deferred, stubbed, parked or left as a known limit, it gets an entry here
   (ID `DF-nnn`, never reused) and, if it is a stub in code, a marker comment at the stub: `// DEFERRED: DF-nnn`.
   `scripts/check_deferrals.py` (part of `pg milestone`) fails if a marker names an ID that is not on this page, or
   if an open stub entry has no marker in the code.
2. **Every entry says six things:** what it is, why it is not built, where it lives (code and docs), the target
   (a milestone or stage, or `unscheduled` with a date by which a target must be chosen), what "done" means, and
   the source (decision and suggestion IDs).
3. **Gate review.** At every milestone gate and phase gate, walk this page. Each entry whose target is at or before
   that gate is built, rescheduled (with a `docs/DECISIONS.md` entry and the new target written here) or dropped
   (with a decision). `unscheduled` entries past their date are forced to one of those three.
4. **Closing.** A finished entry moves to **Closed**, with the date and the commit. Closed entries are never deleted.
5. **Kinds.** *Stub* is code standing in for the real thing. *Deferred* is a feature we decided to build later.
   *Limit* is a known weakness of something that exists. *Process* is a check or habit we do not have yet.
   *Parked* is an idea set aside on purpose with no target.

Last reviewed: 2026-12-23, at the Stage 2 gate, 2.8 (D-099: DF-057 closed, DF-002, DF-047, DF-074, DF-075 and DF-076 re-targeted, DF-086 to DF-089 added; nothing else was due). Before that: 2026-10-29, at the start of 1.9 (this page was created then; DF-004 and DF-006 verified in step 1). Updated 2026-12-09 at 2.6 (DF-004, DF-017, DF-019 closed; DF-080 to DF-084 added; DF-084 closed the same day by D-097), and 2026-12-23 at 2.7 (DF-082 closed).

## A. Stubs and scaffolding in the code

| ID | Kind | What | Why not done | Where | Target | Done when | Source |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DF-002 | Stub | **Scaffolding town fallback**: when content has no game data, creating a world builds a map with `DevCreateMap` and `DevSpawnPawn` instead of the generator | Stripped-down test packs have no generator data | `crates/pg-runtime/src/app.rs` (`create_world`) | **Start of Stage 3**, with DF-012 (it was tied to DF-001, which closed without needing it; D-099) | Every world is made by the generator (tests carry their own fixture content) | D-009 |
| DF-003 | Stub | **Developer commands** (`DevCreateMap`, `DevSpawnPawn`, `DevNudge`, ...) are the only way some tools and tests change the world | They are logged as inputs and developer-only; real gameplay and editor commands replace them over time | `crates/pg-core/src/commands.rs` | Stage 3 (editor and mutation API) and Stage 4 (possession); the dev ones stay dev-only | No release path needs a `Dev*` command | roadmap Stage 3, 4 |
| DF-005 | Stub | **Procedural sprites** stand in for art | No art assets yet; the atlas format is ready for real art | `crates/pg-render/src/sprite.rs`, `atlas.rs` | When you have assets | Real art replaces the generated sprites with no code change outside `pg-render` | D-038 |
| DF-006 | Stub | **Action system pieces, remainder after 2.0**: preconditions and effects are built (D-086). Still missing: **permissions** (who may run an action; needs roles and offices), **costs beyond time** (money), the effects `SetFlag`, `SetField`, `MoveItem`, `SpawnObject` (need flags, ext writes, items, spawn rules), (relationship hostility in plan acceptance was built in 2.1; the script weight hooks `schedule.leisure_weight` (2.2) and `commitment.accept_modifier` (2.6) are built) | Nothing in Stages 1 to 2 needs them | `crates/pg-core/src/action.rs`, `effects.rs` | Permissions Stage 9; money costs Stage 6; the other effects with the stage that adds their storage | Each piece is built where listed, or dropped with a decision | D-021, D-080, D-086 |
| DF-007 | Limit | **Developer fixtures stay on purpose** (decided in 1.9, D-084): the dev probe system and the `WorldState.probe` table, the dev plan source, the dev generators, the `dev.*` RNG streams and the `dev.day_started` event. Game worlds (content with game data) run none of them. They stay because the determinism, divergence and keyframe tests use the probe table as their stand-in for drifted state, and the developer commands and benchmarks (`pg sim --dev-map`, `pg profile`) use the dev map and plan source | Removing them means giving those tests another divergence marker, which buys nothing while game worlds are clean | `crates/pg-core/src/dev.rs`, `world.rs` (`probe`), `rng.rs`, `life.rs`; `pg-cli`; `pg-runtime` tests | Reconsider at Stage 11 (packaging), or sooner if they get in the way; the probe table must not appear in a game save before the schema ships | `probe` is gone from the saved state, or the entry is dropped with a decision | D-009, D-045, D-084 |

## B. Deferred features

| ID | Kind | What | Why not done | Where | Target | Done when | Source |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DF-010 | Deferred | **Accessibility output (AccessKit)**: screen-reader names, roles and focus for every screen; keyboard handling of permission checkboxes; focus handling in drawers | The widget tree already carries names, roles and focus order; the work is the egui integration and a full pass | `crates/pg-ui-model/src/widget.rs`, `pg-app` | Stage 11 | A screen reader can use every screen; the keyboard reaches every control | D-033, D-061, D-063, S-038 |
| DF-011 | Deferred | **Audio service** (sound, music, spoken lines) | Trait and null double exist only | `crates/pg-host` | Stage 11 | Real audio behind the trait; optional text-to-speech (S-033) evaluated | D-026, S-033 |
| DF-012 | Deferred | **Real per-world pack choice**: choosing which packs a world uses when it is made | The content set is built once at launch; a world uses what is loaded. New world lists the packs and Manage packs opens Mods | `crates/pg-runtime/src/mods.rs`, `app.rs`; New world screen | **Start of Stage 3** (the editor and generator controls rework world creation; D-085) | A new world can be made with a different pack set than the one loaded at launch, and a saved world records and restores its own set | D-060, D-077, D-078 |
| DF-013 | Deferred | **Pack settings page**: editing the per-world settings a manifest declares | Per-world pack setting storage does not exist | `crates/pg-content/src/manifest.rs` (`PackSetting`), Mods screen | With DF-012 | Declared settings appear in the pack's pane and New world and are saved with the world | D-078 |
| DF-014 | Deferred | **Mods: reorder load order by dragging**, with the order saved | Needs a drag widget and a saved order that the loader honours | Mods screen, `mods.rs` | **Start of Stage 3**, with DF-012 (D-085) | The player can change the order, it is saved, and the load report shows it | D-078 |
| DF-015 | Deferred | **Mods: pack icons and screenshots** | Needs a manifest field and image loading | manifest, Mods screen | Stage 11 (packaging) | A pack may name an icon file that the list and pane show | D-078 |
| DF-016 | Deferred | **Mods: sort options** beyond the fixed order (base, then by name, failures last) | Not needed until lists are long | Mods screen | `unscheduled` | Sort choices exist | D-078 |
| DF-018 | Deferred | **Batch entry point for hooks** (`S-034`) | Script cost was 3.1 percent of the tick at 200 pawns, under the threshold that justified it | `crates/pg-script` | Only if script cost passes a few percent | Measured benefit and a decision | D-062, S-034 |
| DF-020 | Deferred | **Renderer extras**: building roles drawn differently, day and night tint, animated water | Procedural art first | `crates/pg-render` | `unscheduled` (with real art, DF-005) | Each is drawn | D-052 |
| DF-021 | Deferred | **UI polish**: motion (hover and press easing, windows fading), a custom pixel-friendly UI font, a second look at AI options' Provider box (title and label repeat) | 1.8b was about structure and the base look | `crates/pg-app/src/theme.rs`, `ui.rs`, `docs/UI-DESIGN.md` | Stage 11, or earlier if you ask | Motion and font in the theme; the repeated label fixed | D-070, UI-DESIGN |
| DF-022 | Deferred | **Customisable map sizes**; New world offers three sizes | Stage 3 generator controls | New world, `MapSize` | Stage 3 | The player can set the size | D-038 |
| DF-023 | Deferred | **Player mode** (a world-creation toggle that locks the player to one pawn, blocking observation and possession) | Observation mode, which includes possession, is all the product does today | `crates/pg-ui-model` | Stage 4 | The toggle exists and the modes behave as D-048 describes | D-048 |
| DF-025 | Deferred | **Gossip and second-hand memories** | Needs the memory and relationship layers to settle | `crates/pg-core/src/memory.rs` | Stage 3 | A memory can be passed on with its source and a trust effect | S-053 |
| DF-026 | Deferred | **Template variants** (`S-016`): evaluated against 15 templates, not needed yet | Not enough templates | `crates/pg-content` | Stage 6, once there are 50 or more templates | Variants exist or the decision to drop them is recorded | D-062, S-016 |
| DF-027 | Deferred | **Organism system** (vitals, parts, status effects, pain, consciousness, conditions) | Accepted as Stage 2B | `docs/proposals/organism-system.md` | Stage 2B | The Stage 2B "Done when" | D-039, D-040, S-040 to S-047 |
| DF-028 | Deferred | **Luau type check in `pg pack lint`** | Needs the analyzer built or bundled | `tools/pg-cli` | Stage 11 | `--!strict` errors show before load | S-035 |
| DF-029 | Deferred | **Player2 extras**: server-side NPC memory, game-data store, speech | Not needed for text generation | `crates/pg-ai` | Stage 4 and 11 (evaluate) | Each evaluated and built or dropped | S-033 |
| DF-030 | Deferred | **Editor, mutation API, worldgen API** | Stage 3 | roadmap | Stage 3 | The Stage 3 "Done when" | roadmap |
| DF-031 | Deferred | **Dormancy and acute stepping, declarative effect programs, and the other organism suggestions** | Part of Stage 2B | `docs/SUGGESTIONS.md` | Stage 2B | Their own checks | S-041 to S-047 |
| DF-074 | Deferred | **Oberon kernel carries Playground seams**: `rng::Stream` names Playground's built-in streams (the closed `Kind` part is done in X2) | X1 moved the code unchanged to stay hash-neutral | `crates/ob-kernel/src/rng.rs` | Oberon X4 (D-099) | Streams are registered per game; the kernel keeps `Raw`, `Event` and `Mod`; Playground goldens unchanged | D-093, D-094 |
| DF-075 | Deferred | **Hash domain tag `pg-rows-v1` is fixed in the kernel** (Combat Engine still carries it) | A game-supplied parameter needs the composable world | `crates/ob-kernel/src/hash.rs` | Oberon X4 (D-099) | The tag is supplied by the game; Playground keeps its value and its hashes | D-093 |
| DF-076 | Deferred | **`hooks`, `ext`, `events` and `reason` still live in `pg-core`, and so do the `Pipeline` runner and `System` trait**; `reason` also carries Playground's sentence table | They depend on the world, map, commands and pipeline, or on game data; moving them is not a pure move | `crates/pg-core/src` | Oberon X4 (`hooks`, `ext`) and X5 (`events`, `reason`, the runner) (D-099) | The machinery is in `ob-kernel`, the codes and sentences are registered by the game, goldens unchanged | D-093 |
| DF-078 | Deferred | **Fixed-point `fx` and space traits (seams S6, S7)** | Planned as steps from Combat Engine material; Combat Engine is out of this project's scope and Playground needs neither fractions nor a second kind of space yet | `docs/oberon/ROADMAP.md` §6 | unscheduled (choose by the Oberon split gate, X8) | A game needs fractions or non-tile space; `fx` and `SpatialQuery`/`Navigation` exist in Oberon with the tile map implementing them, Playground pins unchanged | D-095 |
| DF-080 | Deferred | **Pack actions are declarative and one shape only** (2.6): walk to the `at` tile and stay; preconditions and effects are data. Not built: script predicates and effect functions (Blueprint §8.7 `EffectSource`), other parameters (entity, item), `pg.step.*` step templates, `AdjustRelationship`/`AddMemory` about another pawn (they need a pawn parameter), `ai_proposable` | The shape occupations use covers the Stage 2 "Done when" (a pack adds an action); script effects need a per-call view and validated effect lists | `crates/pg-script/src/host.rs` (`action_def`), `luau.rs` (`parse_action`) | Stage 3 (with the mutation API), or sooner if a cookbook sample needs it; `ai_proposable` Stage 10 | A pack can declare a script precondition or effect function and a pawn parameter, validated and replayable | D-096 |
| DF-081 | Deferred | **Pack event kinds**: `eng.events.register` (abstract record and filter variants) and `eng.events.emit` | 2.6 is read-only (DF-017's scope); emitting needs the filter variants and tone rules of §16.5 | `crates/pg-api`, `crates/pg-core/src/events.rs` | Stage 3 (with `pg.world` and the editor), events proper in Stage 8 | A pack registers `<pack>.<kind>` with its variants and emits it through a validated effect | D-096 |

## C. Known limits and tuning debts

| ID | Kind | What | Where | Target | Done when | Source |
| --- | --- | --- | --- | --- | --- | --- |
| DF-040 | Limit | Personality changes how often residents talk by a modest amount; line sets by topic and tone are small | conversation data | Tune with the social report when content grows | A clear, measured difference | D-055 |
| DF-041 | Limit | The map view draws zoomed-out maps at a fractional zoom (tile edges are whole pixels, widths 15 or 16) | `pg-render` | Accepted unless it looks wrong | A decision to keep or snap | D-070 |
| DF-042 | Limit | A* keeps its scores in a `BTreeMap` and there are no region labels for instant reachability. Measured 2026-10-29 (1.9 step 2, D-081): a 50-resident town (the most a town makes) costs 0.057 ms per tick, 0.06 percent of the tick budget; movement is 82 percent of that and the worst single tick is 47 ms (residents leaving for work together) | `pg-core` pathfinding | **Trigger, not a date:** build S-017 and S-021 when any single tick passes 50 ms at 1x or the simulation passes 5 percent of the tick budget at an allowed town size (for example if `MAX_RESIDENTS` is raised, or interiors arrive in Stage 6) | The trigger fires and they are built, or Stage 6 closes without it firing and the entry is dropped | S-017, S-021, D-081 |
| DF-043 | Limit | The Saved worlds pane now warns when a world's packs differ from the ones loaded now; what loading does about it is the existing content compatibility check on load (Blueprint 13). Making differences resolvable, not just reported, needs DF-012 | `pg-runtime`, Saved worlds screen | With DF-012 | A world with a different pack set can be opened with its own set | D-078 |
| DF-044 | Limit | The preview exe shares your normal Playground data folder for saves and settings | `pg preview` | Your choice | A decision | D-071 |
| DF-083 | Limit | **The wall-clock watchdog notices a call only when it returns** (2.6): a slow call is recorded and the pack quarantined from the next tick, but a call that never returns (a hang the fuel counter cannot see) still stops the simulation thread | Interrupting a call from another thread would make results depend on timing | `crates/pg-script/src/host.rs` (`timed_call`) | Stage 11 (the process-isolation decision, Blueprint §23.2) | A hung call is stopped without hanging the game, and the quarantine is still a recorded input | D-031, D-096 |
| DF-086 | Limit | **A failed plan's own reason names who lost it, not what took its place.** "pawn_d no longer has it in their schedule" is on the plan; the cause (a duty or an urgent need) is in that resident's Today's plan, and goes at their next replan or the next day. The other resident's window never says it | `crates/pg-core/src/activity.rs` (`progress`) | Stage 2B, with its first re-pin (the reason text is saved state, so changing it moves pins) | The failed plan's reason carries the cause and both residents' windows show it | 2.8, D-099 |
| DF-087 | Limit | **About one plan in four breaks** in the base town (month digest: 74 asked, 54 kept, 19 broken; 5 of 10 in the 14-resident gate town), because a need that turns urgent takes the time first. The rules are as specified; the amount is tuning | `data/base/data/game` | With the needs tuning in Stage 2B | A share you are happy with, held by a bound in the digest check | 2.8, D-091, D-099 |
| DF-088 | Limit | **Rows of buttons in the developer overlay squeeze their last button** to one letter a line (Close at the first width, the oldest keyframe on the Time tab) | `crates/pg-app/src/ui.rs` | With DF-021 | The rows wrap | 2.8 |
| DF-089 | Limit | **After a rewind while paused, residents are drawn where they were before it** until the game runs again (developer tool; the state itself is right). The drawing glides from the old tile and never advances while paused | `crates/pg-app/src/game_view.rs`, `pg-render` `Interpolator` | With DF-021 | A rewind draws residents at their rewound tiles at once | 2.8 |
| DF-047 | Stub | **Chores and personal goals (priority 4) have no data source**: the planner places them, nothing supplies them. The Roadmap's Stage 2 list does not name them; they belong with jobs and property. Also not built: leisure weighted by *who will be at the place* (plan time cannot know; 2.3's proposals cover meeting friends) and time-of-day windows for duties | Not in the Stage 2 "Done when" | `crates/pg-core/src/schedule.rs` (`Chore`), `life.rs` | Stage 6 (meeting friends was covered by 2.3's proposals) | Occupations or the world can supply chores and the planner places them, with reasons | D-088 |

## D. Process and tooling gaps

| ID | Kind | What | Target | Done when | Source |
| --- | --- | --- | --- | --- | --- |
| DF-051 | Process | Local Linux check (S-060) | Opportunistic; only when easy | A one-command run on Linux | S-060 |
| DF-052 | Process | Cross-OS determinism relies on CI; there is no local macOS or Linux run | Standing | CI stays green | D-048 |
| DF-053 | Process | Real folder and file pickers are tested through a scripted double; the Windows and Linux dialogs have been confirmed by you only for export and import | You confirm Install a pack on a real folder | Confirmed | D-059, D-060 |
| DF-054 | Process | `cargo-fuzz` targets (parser, manifest, archive reader, import, save loader); proptest stands in | Stage 11 | Fuzz targets run in CI | D-011 |
| DF-055 | Process | Edition 2024 migration (optional) | `unscheduled` | Decision | D-003 |
| DF-056 | Process | Branch ruleset requires no status checks; `LICENSE` copyright line to confirm | You | Decision | TODO |

## E. Parked on purpose

| ID | What | Why | Source |
| --- | --- | --- | --- |
| DF-070 | Weather, seasons and fire | Roadmap item parked | S-048, D-040 |
| DF-071 | Animals and non-human humanoids | The physiology profile leaves room | D-040 |
| DF-072 | Anatomy extensions after Stage 2B's base (eyes and ears, neck, spine segments) | After the base | D-040 |
| DF-073 | Body-transformation system (genomes, morph, phases) as an Oberon module: parked indefinitely. Not in the first Oberon release; the user decides later whether and how fully to add it. Oberon keeps its body module to capacities and organism so nothing blocks it | Not a priority; large domain | D-092 |
| DF-077 | Re-basing Combat Engine on Oberon (old step X6, ED-014): out of this project's scope, which is Playground and Oberon only. Parked, not reversed | Scope set by you on 2026-12-09 | D-095 |
| DF-079 | Promoting reusable modules (`ob-actions`, `ob-mind`, `ob-items`, `ob-agents`, `ob-journal`, `ob-body`, `ob-space-grid`, `ob-gen`; old step X7) out of Playground. With one real game there is no evidence to promote them (ED-004); they stay in the game crate behind the seams | Needs a second real game | D-095, ED-004 |

## Closed

| ID | What | Closed | Commit |
| --- | --- | --- | --- |
| DF-057 | Checks required before the Stage 1 gate: S-061 conversation and path scale, S-064 save-size watch, S-070 story digests. All three were done in 1.9 and recorded in `docs/gates/stage-1.md`; the entry had been left open | 2026-12-23 (done 2026-10-29) | 1.9 (D-081, D-082, D-083) |
| DF-082 | Inspector attribution for `commitment.accept_modifier`: asked per pair (`Sim::explain_hooks_about`), and each moved answer records which pack said what (`regard_by`), shown for today's plans | 2026-12-23 | 2.7 (D-098) |
| DF-004 | Empty pipeline slots: the Event slot now runs the built-in EventSystem every tick (delivers the tick's events to pack handlers; S8 presets will run inside it), and Relationship and Maintenance are documented in Blueprint §6.2 as extension-only anchors | 2026-12-09 | 2.6 (D-096) |
| DF-084 | Engine namespace for the script API: engine areas are `eng.*`, Playground's stay `pg.*`, the 0.1 `pg.*` names stay as aliases through 0.x | 2026-12-09 | 2.6 (D-097) |
| DF-017 | Events (read) for scripts: `eng.events.on(kind, fn)` (capability `data`), delivered by the EventSystem with the pawn as a read-only view; errors and refused writes attributed to the pack and `event <kind>` | 2026-12-09 | 2.6 (D-096) |
| DF-019 | Wall-clock watchdog: every call is timed against `script_watchdog_ms`; an overrun becomes a recorded `QuarantinePack` input on the next tick, which replays without a clock (tested with a slow test VM, replayed with the watchdog off). The never-returning case is DF-083 | 2026-12-09 | 2.6 (D-096) |
| DF-045 | Social conflict in the base content: the 30-day, 20-resident digest now shows 5 rifts against 98 warmings and a mixed mood spread (`pg residents digest`, `report`); `pg check` keeps it so (a month with no rift, or more rifts than warmings, fails) | 2026-10-30 | 2.5 |
| DF-024 | Friends seek each other out: residents with a friend and free time ask them to meet (S-055). In the 30-day, 20-resident digest 73 plans are asked, 55 kept, 17 broken, and 7 of 24 friendships of 550 and up cross households (`pg residents report`) | 2026-10-29 | 2.3 |
| DF-046 | Kept and broken plans seen in the base town, the pair cooldown (tested), and bounds on live plans and on the commitments table (tested; finished plans pruned after `keep_days`) | 2026-10-29 | 2.3 |
| DF-050 | `cargo deny` was not part of the local gate; it only failed in CI. `pg milestone` now runs it (skipped with a note when cargo-deny is not installed) | 2026-10-29 | 1.9 step 8 |
| DF-001 | Dev scaffolding in the game pipeline: game worlds ran the scaffolding day counter (changed saved state, emitted a developer event). Taken out of every world with game data; the rest is kept as developer fixtures (DF-007) | 2026-10-29 | 1.9 step 7 (D-084) |
