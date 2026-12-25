# Oberon — engine decision log

Engine decisions are `ED-nnn`. Playground game decisions stay `D-nnn` in `docs/DECISIONS.md`; the decision that created Oberon is Playground **D-092**. A locked `ED` beats every other Oberon document. Superseded entries keep their id.

**Heritage.** Oberon's base is Playground's core (`pg-core` and its service crates). The reference for how a multi-game engine is organised is Chimera (`chimera-core`, TypeScript); its ideas are adapted, its code is not used. Combat Engine's fork of Playground is the second consumer and the evidence for what is general.

**Status:** `locked` · `provisional` · `open`.

| # | Decision | Status |
|---|---|---|
| ED-001 | **Oberon is its own engine**, a separate product from Chimera/Chrysalis. It is a Rust engine whose base is Playground's core. Chimera's documents are reference material only. | locked (D-092) |
| ED-002 | **Playground and Combat Engine are Oberon's first two games.** Playground proves the life-sim shape, Combat Engine the real-time continuous-space shape. | locked |
| ED-003 | **The kernel keeps Playground's rules:** `forbid(unsafe_code)`, no floats, no `HashMap`/`HashSet`, no clocks, no `rand`, no unchecked indexing or `unwrap` on data-derived values, no dependency on the scripting VM. | locked |
| ED-004 | **Promotion on evidence.** A module becomes engine-owned only when two games use the same mechanism. Until then it stays in the game behind a seam. The boundary test is "would a second unrelated game want it with different data?" | locked |
| ED-005 | **Extraction is hash-neutral.** Every Playground golden, digest, pin and scenario is byte-identical across each extraction step. A step that needs a re-pin is a behaviour change and needs its own decision. | locked |
| ED-006 | **One owner.** After the split, an Oberon crate changes only in the Oberon tree. A game configures first, extends second, upstreams third; a local patch needs an `UPSTREAM.md` row. A fix found in a game lands in Oberon first. | locked |
| ED-007 | **Single writer, data over code, then scripts, then engine code.** Carried over unchanged: only the core's apply path writes world state; scripts and AI make typed, validated requests. | locked |
| ED-008 | **Mod API naming:** `eng.*` for engine areas, `pg.*` stays Playground's namespace (API 0.2, Stage 2.6); the 0.1 `pg.*` names stay as aliases through API 0.x. | accepted (2026-12-09, D-097) |
| ED-009 | **Crate prefix `ob-`** (matching `pg-`, `ce-`). | locked (confirmed 2026-11-06) |
| ED-010 | **Scope of the first release:** kernel, content/pack/script/persist/host services, shared CLI, and modules both games use. No transformation system (Playground DF-073), no general renderer (a game owns its renderer), no multiplayer, no marketplace. Room is left for all of them. | locked |
| ED-011 | **Repo shape:** one workspace while extracting (X0 to X5), then its own repo with tagged pins and drift gates (X8). | locked (D-092) |
| ED-012 | **Modularity is Cargo-first.** Crates and features are the primary mechanism. A small run-time module registry (id, depends, provides, slots, tables, event kinds, settings) serves validation, mod loading and reports. Chimera's richer feature graph is adopted only as far as something reads it. | provisional |
| ED-013 | **One CLI** (`ob`) with game plug-in subcommands, replacing diverging `pg-cli` and `ce-cli`. | locked (D-092) |
| ED-014 | **Combat Engine is re-based on Oberon after X4**, before it un-parks its shell, runtime, persistence, script and AI crates. | locked (D-092) |
| ED-015 | **The split is a dependency inversion.** One `Game` trait in `ob-kernel` (state module, commands, calendar, services, kinds, slots, streams, hash domain); `World<G>` is a small kernel world plus the game's state; `Sim<G>`, replay, persistence, scripting and the runtime are generic over the game. Static generics on the hot path; registries stay as data for tools and mods (`ROADMAP.md` §4). The world half is built (ED-020) | open (D-095, D-105) |
| ED-016 | **No `ob-*` crate depends on a `pg-*` crate**, checked by `scripts/check_deps.py` with an allowlist of known violations that shrinks each step and is empty at X8. Built in X3 with one entry (`ob-content` on `pg-api`, until X7) | open (D-095, built D-103) |
| ED-017 | **Stand-in second consumer.** While Combat Engine is out of scope, a headless sample game (`ob-sample`) and a conformance suite (`ob-conformance`: same seed same hash, split run equals whole run, snapshot and restore, save round trip, replay and bisect) prove the kernel boundary. They do not justify promoting modules (ED-004) | open (D-095) |
| ED-018 | **Step list replaced** by `ROADMAP.md` §5 (X3 to X8, X9 later). ED-014 (re-base Combat Engine after X4) is parked with DF-077, not reversed | open (D-095) |
| ED-019 | **A game's content tables are a type parameter of the pack loader.** `ob-content` defines `GameTables` (`parse`, `merge`, `check`); `LoadedPack<G>` and `ContentSet<G>` hold the game's own type, with `()` for a game that has none. Chosen over a run-time table registry because the game's systems read these tables every tick as plain fields. No table is shared between games until two games want it (ED-004) | open (D-103) |
| ED-020 | **A game describes its state once.** `Game` (a marker type) names the state, the schema version, the hash domain, the kinds and the random streams; `StateModule::tables()` is the only list of what is saved and hashed, and the kernel derives the canonical form, table hashes and row hashes from it. The kernel's fields sit directly on `World<G>` and the game's under `world.game`: plain fields rather than `Deref`, so a system can borrow both sides at once and a reader sees who owns what. Table names are checked by a test (`check_declaration`), not at run time. `ext` is for pack components only; a game's own data is typed tables | open (D-105) |
