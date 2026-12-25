# Oberon documentation map

| Doc | Job | Status |
|---|---|---|
| `docs/oberon/INDEX.md` | this map | current |
| `docs/oberon/ARCHITECTURE.md` | what the engine is, what a game supplies, the rules and what stays stable; how to start a game | binding for `oberon/`; as built (X8) |
| `docs/oberon/DECISIONS.md` | engine decision log (`ED-nnn`) | seeded |
| `docs/oberon/ROADMAP.md` | the split plan: Playground as a game on Oberon, steps X3 to X8, risks, open questions | done (D-095; X3 to X8 built); X9 is a separate decision |
| `docs/oberon/ENGINE-VS-GAME.md` | module register: verdict and destination for every Playground module; measured overlap with Combat Engine; the seams | current, updated for X1 to X8 |
| `docs/reference/architecture-blueprint-v3.34.md` §2.1 | what Playground supplies to the engine | binding for `playground/` |
| `oberon/ob-sample`, `oberon/ob-conformance` | the smallest game on Oberon, and the checks every game must pass; the place to start reading for a new game | built (X5) |
| `docs/proposals/engine-extraction.md` | the reasoning and the interleave with Stage 2; its step list from X3 on is replaced by `ROADMAP.md` | accepted (D-092) |
| `docs/DECISIONS.md` D-092 | the Playground-side decision creating Oberon | accepted |
| `docs/gates/oberon-split.md` | the gate report of the split | awaiting your review |
| `docs/DEFERRALS.md` DF-073 | transformation system, parked indefinitely | parked |

Precedence for Oberon questions: `docs/oberon/DECISIONS.md` > `docs/oberon/ARCHITECTURE.md` > `docs/oberon/ROADMAP.md` (steps) and `docs/oberon/ENGINE-VS-GAME.md` (what goes where) > `docs/proposals/engine-extraction.md`. Playground's Blueprint (now v3.34) is binding for Playground.

## Planned, not yet written

`PACK-MODEL.md` (adapted from Playground Blueprint §23 with `eng.*`), `MODULES.md` (module registry and dependency rule), `OWNERSHIP.md` (one-owner rule, drift gate, `UPSTREAM.md` format), `CONSUMERS.md` (Playground and Combat Engine pins and state).

## Reference (not binding)

Chimera, `Game Projects/chimera-core/docs/`: `ENGINE-VS-GAME.md`, `OWNERSHIP.md`, `CONSUMERS.md`, `FEATURE-GRAPH.md`, `DIRECTED-SIMULATION.md`, `PACK-MODEL.md`. Combat Engine: `docs/FOUNDATION-ABSORPTION.md`, `docs/SIMULATION-LOD.md`.
