# Oberon documentation map

| Doc | Job | Status |
|---|---|---|
| `docs/oberon/INDEX.md` | this map | draft |
| `docs/oberon/DECISIONS.md` | engine decision log (`ED-nnn`) | seeded |
| `docs/oberon/ROADMAP.md` | the split plan: Playground as a game on Oberon, steps X3 to X8, risks, open questions | proposed (D-095) |
| `docs/oberon/ENGINE-VS-GAME.md` | module register: verdict and destination for every Playground module; measured overlap with Combat Engine; the seams | X0 draft |
| `docs/reference/architecture-blueprint-v3.24.md` §2.1 | the binding layering, crate rules, seam contracts and extraction invariants | v3.24 draft |
| `docs/proposals/engine-extraction.md` | the reasoning, extraction steps X0 to X8 and the interleave with Stage 2 | accepted (D-092) |
| `docs/DECISIONS.md` D-092 | the Playground-side decision creating Oberon | accepted |
| `docs/DEFERRALS.md` DF-073 | transformation system, parked indefinitely | parked |

Precedence for Oberon questions: `docs/oberon/DECISIONS.md` > `docs/oberon/ENGINE-VS-GAME.md` > `docs/proposals/engine-extraction.md`. Playground's Blueprint (now v3.24) is binding for Playground; v3.24 (§2.1) adds the Oberon layering and extraction contract.

## Planned, not yet written

`ARCHITECTURE.md` (kernel contract: world, slots, ids, calendar, replay), `PACK-MODEL.md` (adapted from Playground Blueprint §23 with `eng.*`), `MODULES.md` (module registry and dependency rule), `OWNERSHIP.md` (one-owner rule, drift gate, `UPSTREAM.md` format), `CONSUMERS.md` (Playground and Combat Engine pins and state).

## Reference (not binding)

Chimera, `Game Projects/chimera-core/docs/`: `ENGINE-VS-GAME.md`, `OWNERSHIP.md`, `CONSUMERS.md`, `FEATURE-GRAPH.md`, `DIRECTED-SIMULATION.md`, `PACK-MODEL.md`. Combat Engine: `docs/FOUNDATION-ABSORPTION.md`, `docs/SIMULATION-LOD.md`.
