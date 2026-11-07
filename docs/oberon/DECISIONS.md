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
| ED-008 | **Mod API naming:** `eng.*` for engine areas, `pg.*` stays Playground's namespace (API 0.2, Stage 2.6). | provisional |
| ED-009 | **Crate prefix `ob-`** (matching `pg-`, `ce-`). | provisional, confirm before X1 |
| ED-010 | **Scope of the first release:** kernel, content/pack/script/persist/host services, shared CLI, and modules both games use. No transformation system (Playground DF-073), no general renderer (a game owns its renderer), no multiplayer, no marketplace. Room is left for all of them. | locked |
| ED-011 | **Repo shape:** one workspace while extracting (X0 to X5), then its own repo with tagged pins and drift gates (X8). | locked (D-092) |
| ED-012 | **Modularity is Cargo-first.** Crates and features are the primary mechanism. A small run-time module registry (id, depends, provides, slots, tables, event kinds, settings) serves validation, mod loading and reports. Chimera's richer feature graph is adopted only as far as something reads it. | provisional |
| ED-013 | **One CLI** (`ob`) with game plug-in subcommands, replacing diverging `pg-cli` and `ce-cli`. | locked (D-092) |
| ED-014 | **Combat Engine is re-based on Oberon after X4**, before it un-parks its shell, runtime, persistence, script and AI crates. | locked (D-092) |
