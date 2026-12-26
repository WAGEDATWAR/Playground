# Oberon split gate report

The gate of `docs/oberon/ROADMAP.md` step X8, and what became of the plan's rules. Tested by Claude on 2026-12-25 in a
Linux container, against a release build of `main` from before X8 (3c4ab74).

**Status: every clause passes. The tags `ob-v0.1.0` and `m-split` wait for your word.**

## The gate, clause by clause

| # | Clause | Evidence | Rerun |
| --- | --- | --- | --- |
| 1 | **Playground runs, saves, loads and replays exactly as before** | `pg check --full` passes 48 of 48 on both builds, with every golden, digest, scenario and the 30-day soak hash (`1a86e755`) equal. The output of 57 commands was compared: a replay log, a save, an export, an import, bisect and diff, schemas, the API reference, AI requests, pack lint and pack tests. They differ in the time of saving, in measured times and in the help text | `pg check --full` |
| 2 | **`ob-sample` builds with Playground deleted from a scratch copy of the tree** | More than asked: the whole engine builds there, its 525 tests pass, and `ob` grows an orchard. The copy holds `oberon/` and the workspace files only | `python scripts/check_engine_alone.py`, also in CI |
| 3 | **Tags `ob-v0.1.0` and `m-split`** | Not set. `m-split` would publish a release (D-100) | your decision |

## The rules of the plan

| Rule | Result |
| --- | --- |
| No recorded hash moves (ED-005) | Held in all steps, X1 to X8: no pin was recorded again |
| No engine crate depends on a game crate (ED-016) | Held since X7, checked by `scripts/check_deps.py`; the list of exceptions is empty |
| A second consumer (ED-017) | Orchard (`ob-sample`) runs on the kernel, scripts, saves, the loop and now the developer tool |
| At most 5% slower at each step | Held. A generated town of 12 residents for 4,000 ticks takes 123.8 million instructions, before X8 124.0 million. `pg bench` on this machine varies more between two runs of one build than between the builds |
| Tests | 1,083 in the workspace, 525 of them in the engine |

## What differs from the plan

- **`pg` is not an alias of `ob`.** Rust links a game into the program that runs it, so there is one tool per game, built
  from the same library `ob-cli`. `ob` is the tool of the sample game (ED-024). Every `pg` command works as before.
- **Some commands another game would want are still Playground's** (`check`, `pins`, `bench`, `save`, `pack test` and
  others), because they read its fixtures (DF-097).
- **`data/`, `packs/`, `golden/`, `fixtures/` and `scenarios/` stay at the root** and did not move into `playground/`:
  saves, scenarios, scripts and release packages name these paths.
- **Not part of the split, as agreed earlier:** fractions and traits for space (DF-078), budgets for systems (DF-094),
  shared modules (DF-079), Combat Engine (DF-077), a repository of its own (X9).

## Not tested

- Saved AI keys against a real credential store on Windows. The names they are stored under are held by a test
  (D-109).
- The game window by hand. `pg-app --smoke` passes.
