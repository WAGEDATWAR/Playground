# Stage 2 gate report

Roadmap v4.9, Stage 2 "Done when", checked clause by clause, then the gate items from `docs/PLAN.md` (2.8). Tested by
Claude on 2026-12-23, after Gabe handed the gate over (D-099). "Local" is a Linux container, with the window drawn by a
software GPU. "CI" is Windows, Linux and macOS.

**Status: every clause passes. One bug was found and fixed on the way. The tag `m2.8` waits for the merge.**

## The Stage 2 "Done when", clause by clause

| # | Clause | Evidence | Rerun |
| --- | --- | --- | --- |
| 1 | **Repeat runs from the same seed and inputs give the same valid schedules** | The state hash covers every schedule, and the final hash of each scenario is pinned. Every day is run a second time from its snapshot on another thread count and must match. Every resident's day is checked for validity at every slot boundary | `pg scenario run scenarios/gate-stage2-town.json` |
| 2 | **Accepted plans reserve both residents** | At every boundary, a plan just accepted must be held by both at the agreed slots: 10 of 10 in the gate town's first 14 days, 18 of 18 with the pack, 45 of 45 in the soak. A plan one side later loses must be settled at the next boundary | the same, and `scenarios/soak-30-days.json` |
| 3 | **Conflict outcomes are explainable** | Every answer and outcome must carry a reason with a sentence, a refusal or failure must say why, and a resident who loses a plan must have the cause in their day. In the reloaded gate town three residents ask one for the same time: the first gets it, the second is refused with the reason, the third may move and gets another time | the same; `pg schedule explain` |
| 4 | **A sample pack adds an action and a system that run deterministically under replay** | `tai_chi`: pack golden, also with every script VM rebuilt each day; 14 days in a town, then saved, reloaded and run on | `pg pack test packs/cookbook/tai_chi`; `pg scenario run scenarios/gate-stage2-pack.json` |

As Roadmap §8 asks, clauses 1 to 4 are also checked on a saved and reloaded world.

## The other 2.8 gate items

| Item | Result |
| --- | --- |
| **30-day soak with bounds** (20 residents, three script packs) | Pass, hash unchanged (`1a86e755`). At most 3 plans open at once (limit 10), 7 plan rows (30), 15 shared-plan memories in one head (30), 182 memories in all (200), journal at its cap of 120, save 147 KB (250 KB) |
| **Full milestone check** | `pg milestone`: 8 of 8 steps; 990 tests; 48 of 48 in `pg check --full`. No existing pin moved |
| **Cross-OS pins** | Pass on Windows, Linux and macOS: the full test job, which includes `pg check` and every pin but the soak's, and the 30-day soak on Windows and Linux. GitHub had no macOS machine free for the macOS soak, so it never started; it is queued again. The macOS test job reproduced every other pin |
| **Speed** | 50 residents on 96x72: 0.077 ms a tick, 0.08 percent of the budget at 1x; worst single movement tick 30 ms, under the 50 ms trigger of DF-042. Measured in the container, so not comparable with the Stage 1 figures |
| **Deferral walk** | DF-057 closed; DF-002, DF-047, DF-074, DF-075 and DF-076 re-targeted; DF-088 to DF-091 added. Nothing due is left open |

## In the game window

Played with mouse and keyboard: turned on developer mode, allowed and enabled the `tai_chi` pack in Mods, restarted,
made a 14-resident world and ran it at 27x into day 4.

- **The 2.7 inspector works.** It names the pack beside the action in the header and in Today's plan, shows the data the
  pack keeps and what changes it, what the pack would answer for each person, and a plan it had moved ("Carlos Fischer's
  plan with Tess Fischer, under way: packs moved the answer by 168 (by tai_chi 168)"). A precondition that failed names
  the pack too.
- Residents met as planned, and the journal said so.
- Rewinding to an earlier keyframe, then Save and quit, relaunch and Continue came back at the same tick with the same
  state hash.
- All fourteen `--demo` screens drew.

## What this gate found

- **A movable plan could move for one resident only** (fixed). When a need or duty took the time of an accepted plan
  marked reschedulable, that resident's copy moved and the other's stayed. Both now move, or the plan fails with the
  reason. The game never marks its own plans that way, so nobody could have met this in play.
- **About one plan in four breaks** (month digest: 74 asked, 54 kept, 19 broken), because urgent needs come first.
  That is the specified rule; how often is tuning (DF-089).
- **A failed plan says who lost it, but the cause is only in that resident's own day** (DF-088).
- Two cosmetic faults in the developer overlay (DF-090, DF-091).

## What this gate does not claim

- The window was not opened on Windows or macOS, or on a real graphics card. The drawing and window crates (`pg-app`,
  `pg-render`) have not changed since `m2.5`; CI runs the app's smoke test on all three systems without a window.
- The native file dialogs were not tested (DF-053), nor AI-written lines with a live provider.
- Nobody has judged by eye whether the town is fun to watch.
