# TODO — rolling working notes

Updated every time work starts, stops or changes direction. Newest status at the top.

## Current focus

**Stage 1 is closed** (1.9 accepted 2026-10-29, tagged `m1.9`; report `docs/gates/stage-1.md`). **Stage 2 is under way** (plan accepted, D-085): 2.0 (action preconditions and effects, D-086) and 2.1 (commitment outcomes, D-087, Blueprint v3.18) are done. 2.2 free-time scheduler is done (D-088, Blueprint v3.19; re-pinned). 2.3 friends seek each other out is done (D-089, Blueprint v3.20; re-pinned). 2.4 was accepted at your checkpoint. 2.5 social tuning is done (D-091; data only; re-pinned; DF-045 closed). **2.6 modding API 0.2 is done (2026-12-09, D-096, Blueprint v3.25; in review as a PR):** `pg.actions.register`, `commitment.accept_modifier`, the built-in EventSystem and `eng.events.on`, the wall-clock watchdog as a recorded `QuarantinePack` input, `pg api docs`, API_VERSION 0.2; no golden moved; 978 tests pass. **2.7 cookbook sample for systems and actions is done (2026-12-23, D-098, Blueprint v3.26; in review as a PR):** `packs/cookbook/tai_chi` adds an action, a system, an event handler and a plan-answer hook; pack golden with VM reload, a shadow-verified scenario (`scenarios/cookbook-tai-chi.json`), and the inspector names the pack for the action, the stored data and each plan answer it moved (DF-082 closed); no existing golden moved. **Next: the 2.8 gate (checkpoint)**, then Oberon X3. AccessKit is Stage 11 (DF-010).

**Known, scheduled:** the map view still draws generated towns with the painter-based view (the real renderer is 1.6); building roles are not yet drawn differently; conversation bubbles and the inspector panel come with 1.6/1.7 (the data and `pg residents inspect` exist now).

**Parked (come back later):** weather, seasons and fire (S-048, Roadmap section 12 item 8); animals and non-human humanoids (the physiology profile leaves room); anatomy extensions after Stage 2B's base (eyes and ears, neck, spine segments); customisable map sizes (Stage 3 generator controls); real art assets to replace procedural sprites.

**Oberon split plan (D-095, 2026-12-09): awaiting your review.** `docs/oberon/ROADMAP.md` lays out how Playground becomes a game on Oberon: X3 clean services and content split, X4 kernel world, X5 generic tick, commands and replay (with `ob-sample` and `ob-conformance`), X6 calendar, X7 service inversion, X8 Playground as a consumer. Scope is Playground and Oberon only (Combat Engine re-base parked, DF-077). Order settled: keep the interleave, so **Stage 2.6 to 2.8 come first** and X3 starts after the 2.8 gate. Script namespace settled 2026-12-09: `eng.*` for engine areas, `pg.*` for Playground's, 0.1 `pg.*` names kept as aliases (D-097). Still open in §8: the game crate name. Baseline before the work: build and 957 tests green on Linux; after 2.6, 981.

**Oberon (D-092, 2026-11-06):** the core is becoming its own engine, Oberon, shared with Combat Engine. Plan and interleave schedule in `docs/proposals/engine-extraction.md` (§7.5). X0 register drafted in `docs/oberon/` (INDEX, DECISIONS ED-001..014, ENGINE-VS-GAME): awaiting your review of its section 8 open items. Blueprint v3.22 (§2.1) drafted, `ob-` prefix confirmed (ED-009). X1 done (D-093, Blueprint v3.23): `ob-canon` + `ob-kernel` exist, hash-neutral. X2 done (D-094, Blueprint v3.24): open `KindId`/`KindSet` and the slot registry/order rule in `ob-kernel`, hash-neutral. Next: Stage 2.6 proper (the mod API work), then X3 after the 2.8 gate. Transformation parked as DF-073.

## CI status

The repository is public (D-047), so GitHub Actions minutes are free again. Locally, `cargo run --release -p pg-cli -- check --full` stays the gate before a push; S-050 will make CI cheaper.

## Blocked / waiting on user

- [x] (done 2026-10-07, id in `pg_ai::login::CLIENT_ID`; terms at `player2.game/devtos` still worth a read before release) **Register a Player2 `client_id`** for this game (Roadmap §12 item 8) and confirm the API base URL and terms (`player2.game/devtos`). Until then `pg ai login player2` uses a placeholder the provider will likely refuse. Not blocking 0.8.

## Mods menu: not built yet (for the polish pass, you asked to note these)

The Mods screen is built as a list and detail (D-076) and the polish items that could be built now are done (D-078): about fields, API version, base size, dependency auto-enable, per-world pack warning, copy error, search, in-place update, Remove confirmation. **Still deferred:** drag to reorder load order (needs a drag widget and a saved order); a pack's own settings page (the manifest declares settings, but per-world setting storage does not exist yet); pack icons (needs a manifest field and image loading); real per-world pack choice (the content set is built once at launch); keyboard handling for the permission checkboxes (Stage 11 accessibility); sorting options beyond the fixed order.

## Remaining 1.7 work, in the order we will do it

(Steps 1 to 6 are done. The UI layout pass is now milestone 1.8b in `docs/PLAN.md`; its progress is in Current focus above.)

1. ~~**S-069 social report and S-067 console extras**~~ done (D-054) (easy, small, no state changes): the report is the tuning aid for the next step; the console extras are model and shell only.
2. ~~**Social refinement batch: S-056 personality, S-057 per-turn tone and line bands, S-054 remember-when callbacks**~~ done (D-055) (medium; changes saved state, so one re-pin for all three, tuned with the social report).
3. ~~**S-058 town journal**~~ done (D-056) (medium; built from the event catalog's severities; observation and possession modes only, D-048).
4. ~~**S-039 main-menu backdrop**~~ done (D-057) (medium; reuses the renderer and a tiny seeded town; pure polish, so after the screens settle).
4b. ~~**Journal persistence**~~ done (D-058) (important to you; schema 4 is unshipped, so now is the cheap moment): the journal becomes part of the saved world (a bounded table of entries in the world state, written as a logged consequence of events so replays reproduce it), loads with the world, is hashed, and is covered by the fixtures, the shape file and the pins; the runtime stops keeping its own copy. Next after the backdrop.
5. ~~**S-037 native dialogs with `rfd`**~~ done (D-059; please click Export and Import once on your machine) (medium; new dependency and licence check, per-OS behaviour; import, export and pack installation).
6. ~~**Mods screen**~~ done (D-060; please try Install a pack... once with the real folder dialog) (largest; list, enable and disable, capability approval, errors, safe-mode launch; needs the enabled set saved and the loader to honour it).
7. **S-038 AccessKit** MOVED to Stage 11 accessibility (D-063) (small to enable, long to verify: last, once every screen's widget tree is final, then checked on the three systems).
S-072 smooth zoom and pan is done (D-072): please try it in a preview build and say if it still feels choppy; the time constants are in `crates/pg-app/src/game_view.rs` (0.07 s zoom, 0.22 s glide).

## Next up

1. ~~Owner repository settings~~ done 2026-10-08: branch ruleset on `main` (no deletion, no force push, admin bypass), private vulnerability reporting, secret scanning. Optional: require status checks once S-050 makes CI cheap and stable. Still to confirm: the copyright line in `LICENSE` (currently "WAGEDATWAR and the Playground contributors").
2. ~~1.4b Process and safety net~~ done (D-049): `pg pins`, `pg schema`, `pg milestone`, `pg bench`, cheaper CI, property tests, plateau soak.
3. ~~1.5 AI lines~~ done (D-050); S-054 and S-057 moved to 1.6/1.7. **Done early in 1.6 (D-051):** generated lines are recorded into the history and recalled from the memories. **Next:** 1.6 native renderer (checkpoint for you): S-069 social report first; the renderer must call `set_dialogue_focus` and draw bubbles from `DialogueService::lines`.
4. 1.6 Native renderer (checkpoint): S-069 social report first; render benchmark targets.
5. 1.7 (S-056, S-058 observation and possession modes only, S-067) and 1.8 are done and tagged; 1.8b UI layout pass; then S-061, bench suite coverage, S-064; 1.9 gate (S-070 digest golden in `pg check --full`).
6. Later: S-055 (Stage 2), S-053 (Stage 3), S-060 only when easy.

Modes (D-048): observation mode includes possession and is all the product does today; player mode (a world-creation toggle locking the player to one pawn, blocking observation and possession) comes with possession in Stage 4.

## Shell note

Tool shells start without the Rust PATH. Use PowerShell and prefix commands with
`$env:Path = [Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')`.
Python is available for scripts (`scripts/check_deps.py`). Avoid bash heredocs containing many quotes; write files with the Write tool.

## Notes (non-obvious things to remember)

- The skeleton now compiles and passes local checks on Windows (verified 2026-10-06 with Rust 1.99.0). CI on Linux/macOS is still unverified.
- `Cargo.toml` license is a placeholder (`UNLICENSED`); needs a decision before any public release (`DECISIONS.md`).
- `rust-toolchain.toml` pins `1.99.0`. CI uses `dtolnay/rust-toolchain@stable`; it should honor the pin via rust-toolchain.toml (verify on first CI run).
- Edition 2021 kept for now; toolchain 1.99.0 supports 2024, so migrate deliberately (`cargo fix --edition`) as a small separate commit if wanted.
- The three reference docs still carry stale file names/versions in Downloads; the copies here are named by version.
- Earlier correction: the old TypeScript prototype is **not** a porting oracle; the Rust core is built fresh from the Blueprint (Roadmap §11).

## Done log

- 2026-10-06: Read the three reference documents; created repo skeleton (14 crates, workspace manifest, lint policy for `pg-core`); saved reference docs under `docs/reference/`; wrote `PLAN.md`, `TODO.md`, `SUGGESTIONS.md`, `DECISIONS.md`, `README.md`, `CLAUDE.md`.

- 2026-10-06: Verified toolchain; pinned Rust 1.99.0; `cargo fmt`, build, clippy, test all clean; added `scripts/check_deps.py` (dependency rule from Blueprint §1, restricts `mlua`/`wgpu`/`winit`/`egui`/`rand` to allowed crates) and wired it into CI.
- 2026-10-06: **0.1 determinism primitives** in `pg-core`: `id` (EntityId/Kind/IdCounters, canonical base36 text), `table` (sorted `Table<T>`), `num` (Permille/NeedValue/Affinity, round_half_up_div, muldiv, scale_permille), `rng` (FNV-1a+SplitMix64 construction, counter-based `Rng` with range/int_in/chance/pick/shuffle, stream names), `canon` (integer-only canonical serialization), `hash` (BLAKE3 state hash + per-table combine), `vectors` (published + pinned test vectors). 48 unit/property tests. Dev tools: `pg selftest | rand | hash | id`. Added `deny.toml`, CI selftest + cargo-deny jobs.
- 2026-10-06: Accepted 0.1; tagged `m0.0` (bootstrap) and `m0.1`; pushed (credentials already stored by Git Credential Manager); CI: actions forced to Node 24.
- 2026-10-06: **0.2 time, tick pipeline, input log, replay**: `time` (SlotMinutes, Clock, TimeFlags), `world` (minimal WorldState + per-table hashes), `input` (SimInput, ordered InputQueue, Canon round-trip), `pipeline` (13 slots, cadence, anchored extensions, trace), `sim` (step, snapshot/restore, per-day hashes with per-table hashes), `replay` (integer-only log, verify, tamper detection), `dev` scaffolding. 90 core tests incl. property tests (split run anywhere == whole run). Dev tools `pg sim|replay|time|pipeline`. Golden replay in CI.
- 2026-10-06: **0.3 content system**: new `pg-canon` crate (Canon + strict integer-only JSON parser, 19 tests incl. property tests); `pg-content` (ids, report, schema, component registry, templates, resolver, manifest, pack loader, content set; 68 unit tests + 5 base-pack integration tests); `data/base` pack (15 templates incl. the Blueprint example chains); `pg content lint|list|resolve|components`. Blueprint bumped to v2.1 (pg-canon, pack/namespace rules). Decisions D-010..D-012.
- 2026-10-06: Accepted 0.3 (`m0.3`). Scheduled all suggestions across milestones/stages and folded them into Blueprint v2.3, Roadmap v4.2 (principle 16, [DX] items), Design Document v3.1 (D-013).
- 2026-10-06: **0.4 world state and spatial**: maps, objects + containment, pawns + occupancy, A* + cache + batch executor, MovementSystem, dev commands, replay v2 with diff/bisect, hints, ScopedThreads, `pg map` tools, golden replay v2. 160+ tests; decisions D-014..D-017; suggestions S-017..S-019.
- 2026-10-06: **0.5 scheduler and actions skeleton**: see Current focus. Found while testing: two pawns cannot share a meeting tile (added `meet_at` + radius), the activator ends tasks at the boundary tick before the activity system runs (performing ends at `end - 1`), and a slot-length change invalidates schedules and commitments (handled). Logged D-019..D-021, S-021.
- 2026-10-07: **0.6 persistence**: see Current focus. Findings: `Canon` key order vs RFC 8785 (D-022); only the fastest zstd level exists in the pure-Rust encoder; a replay log is tiny, so the useful compression and trimming target is the world snapshot in bundles.
- 2026-10-07: **0.7 host services and AI client skeleton**: see Current focus. Findings: real providers return floats, so the AI boundary uses `serde_json` instead of the core parser; the keyring ecosystem changed shape (v4, per-platform store crates behind a `v1` feature); `webpki-roots` needs a data-license entry in `deny.toml`.
- 2026-10-07: Accepted 0.7. Added Player2 as a provider (D-027): adapter, provider-chosen model, free credits check, device-code sign-in protocol (`pg_ai::login`), `pg ai login`; 506 tests. Accepted S-022..S-030 and placed them (D-028); specs bumped to Blueprint v2.7, Roadmap v4.4, Design Document v3.2.
- 2026-10-07: **0.8 runtime and debuggability groundwork**: see Current focus. Findings: a persistent pool cannot host borrowed path jobs without `unsafe` (D-030); 200 pawns cost 0.10 ms per tick, so S-017 is not needed yet; the GUI stack needed three license/advisory entries in `deny.toml`.
- 2026-10-07: **0.9 ScriptVm spike**: see Current focus. Findings: Luau fast-calls bypass removed globals (compiler options needed), the pattern matcher is fuel-interruptible, `mlua` integers are `i64`, metatables must be frozen on attach; scripts cost 12 us per handler call and 1.6% of the tick for 200 pawns. Player2 client id registered and built in.

- 2026-11-01: retired the old Python prototype folder after review (kept S-073 for its fallback dialogue lines) and removed the redundant clone `test/Playground` (an old copy of this repo, nothing unique). Project folder renamed to `Playground`.
