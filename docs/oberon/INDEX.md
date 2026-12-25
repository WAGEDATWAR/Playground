# Oberon documentation map

| Doc | Job | Status |
|---|---|---|
| `docs/oberon/INDEX.md` | this map | draft |
| `docs/oberon/DECISIONS.md` | engine decision log (`ED-nnn`) | seeded |
| `docs/oberon/ROADMAP.md` | the split plan: Playground as a game on Oberon, steps X3 to X8, risks, open questions | accepted (D-095); X3 to X5 built, X6 next |
| `docs/oberon/ENGINE-VS-GAME.md` | module register: verdict and destination for every Playground module; measured overlap with Combat Engine; the seams | X0 draft, updated for X1 to X5 |
| `docs/reference/architecture-blueprint-v3.30.md` §2.1 | the binding layering, crate rules, seam contracts and extraction invariants | binding; as built up to X5 |
| `crates/ob-sample`, `crates/ob-conformance` | the smallest game on Oberon, and the checks every game must pass; the place to start reading for a new game | built (X5) |
| `docs/proposals/engine-extraction.md` | the reasoning and the interleave with Stage 2; its step list from X3 on is replaced by `ROADMAP.md` | accepted (D-092) |
| `docs/DECISIONS.md` D-092 | the Playground-side decision creating Oberon | accepted |
| `docs/DEFERRALS.md` DF-073 | transformation system, parked indefinitely | parked |

Precedence for Oberon questions: `docs/oberon/DECISIONS.md` > `docs/oberon/ROADMAP.md` (steps) and `docs/oberon/ENGINE-VS-GAME.md` (what goes where) > `docs/proposals/engine-extraction.md`. Playground's Blueprint (now v3.30) is binding for Playground; its §2.1 holds the Oberon layering and extraction contract.

## Planned, not yet written

`ARCHITECTURE.md` (kernel contract: world, slots, ids, calendar, replay; written at X8), `PACK-MODEL.md` (adapted from Playground Blueprint §23 with `eng.*`), `MODULES.md` (module registry and dependency rule), `OWNERSHIP.md` (one-owner rule, drift gate, `UPSTREAM.md` format), `CONSUMERS.md` (Playground and Combat Engine pins and state).

## Reference (not binding)

Chimera, `Game Projects/chimera-core/docs/`: `ENGINE-VS-GAME.md`, `OWNERSHIP.md`, `CONSUMERS.md`, `FEATURE-GRAPH.md`, `DIRECTED-SIMULATION.md`, `PACK-MODEL.md`. Combat Engine: `docs/FOUNDATION-ABSORPTION.md`, `docs/SIMULATION-LOD.md`.
