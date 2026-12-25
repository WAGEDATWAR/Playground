//! Watches residents' shared plans while a soak runs (Stage 2 gate).
//!
//! The Roadmap's Stage 2 "Done when" says accepted plans reserve both residents and conflict outcomes are
//! explainable. A final hash cannot show either, so a soak with a `plans` section looks at the world right
//! after every slot boundary (the only moment plans change) and fails when:
//!
//! * a resident's day is not structurally valid;
//! * a plan that was just accepted is not held by both residents at the agreed slots;
//! * one side lost an accepted plan and the plan was not moved for both or closed at the next boundary, or
//!   that resident's day does not say why it was lost;
//! * an answered or finished plan carries no reason, a reason with no sentence, or a refusal that does not
//!   say why.
//!
//! It reads the world and never writes it, so a watched run and an unwatched run give the same hash.

use pg_core::commitment::{CommitState, Commitment};
use pg_core::gamedata::COMMITMENT_MEMORY_KEYS;
use pg_core::id::EntityId;
use pg_core::read::{ReadError, Reader};
use pg_core::reason::{ReasonCode, Source};
use pg_core::sim::Sim;
use pg_core::time::{TICKS_PER_DAY, TICKS_PER_GAME_MINUTE};
use pg_core::world::WorldState;
use std::collections::{BTreeMap, BTreeSet};

/// The `plans` section of a soak: bounds on what plans may accumulate, and the least that must happen for
/// the run to have shown anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanBounds {
    /// Plans still open (proposed, accepted or active) at any one boundary.
    pub max_live: Option<usize>,
    /// Rows in the commitment table, finished plans included.
    pub max_kept_rows: Option<usize>,
    /// Memories of shared plans in any one head.
    pub max_memories_per_pawn: Option<usize>,
    pub accepted_min: usize,
    pub completed_min: usize,
    pub declined_min: usize,
}

impl PlanBounds {
    pub fn from_reader(r: Reader<'_>) -> Result<PlanBounds, ReadError> {
        r.only(&[
            "max_live",
            "max_kept_rows",
            "max_memories_per_pawn",
            "accepted_min",
            "completed_min",
            "declined_min",
        ])?;
        let get = |key: &str| -> Result<Option<usize>, ReadError> {
            match r.maybe(key)? {
                Some(v) => Ok(Some(v.reader().usize()?)),
                None => Ok(None),
            }
        };
        Ok(PlanBounds {
            max_live: get("max_live")?,
            max_kept_rows: get("max_kept_rows")?,
            max_memories_per_pawn: get("max_memories_per_pawn")?,
            accepted_min: get("accepted_min")?.unwrap_or(0),
            completed_min: get("completed_min")?.unwrap_or(0),
            declined_min: get("declined_min")?.unwrap_or(0),
        })
    }
}

/// What a watch has seen so far.
#[derive(Clone, Debug, Default)]
pub struct PlanWatch {
    /// The last state seen of every plan, removed rows included.
    seen: BTreeMap<EntityId, CommitState>,
    /// How many plans reached each state, by its name.
    reached: BTreeMap<&'static str, usize>,
    /// Accepted plans one side no longer held at the last boundary; the next one must move them for both or close them.
    broken: BTreeSet<EntityId>,
    lost: usize,
    most_live: usize,
    most_rows: usize,
    most_memories: usize,
}

impl PlanWatch {
    /// Runs one day, looking at the world after every slot boundary.
    pub fn run_day(&mut self, sim: &mut Sim) -> Result<(), String> {
        let mut left = TICKS_PER_DAY;
        while left > 0 {
            let world = sim.world();
            let slot =
                (u64::from(world.game.settings.slot_minutes.get()) * TICKS_PER_GAME_MINUTE).max(1);
            // The boundary's own tick has run once the clock stands one past it.
            let past = (world.clock.tick() + slot - 1) % slot;
            let step = (slot - past).min(left);
            sim.run_ticks(step).map_err(|e| e.to_string())?;
            left -= step;
            // A day that began between boundaries also ends between them; nothing to look at there.
            if sim.world().clock.tick() % slot == 1 % slot {
                self.observe(sim.world())?;
            }
        }
        Ok(())
    }

    /// Checks one moment. Called right after a slot boundary.
    pub fn observe(&mut self, w: &WorldState) -> Result<(), String> {
        for (id, p) in w.game.pawns.iter() {
            if let Some(s) = &p.schedule {
                s.check_invariants()
                    .map_err(|e| format!("{id} has an invalid day: {e}"))?;
            }
            let plans = p
                .memories
                .iter()
                .filter(|m| {
                    m.summary_key
                        .as_deref()
                        .is_some_and(|k| COMMITMENT_MEMORY_KEYS.contains(&k))
                })
                .count();
            self.most_memories = self.most_memories.max(plans);
        }
        let mut broken = BTreeSet::new();
        for (id, c) in w.game.commitments.iter() {
            let before = self.seen.insert(id, c.state);
            let fresh = before != Some(c.state);
            if fresh {
                *self.reached.entry(c.state.name()).or_default() += 1;
                check_reason(c)?;
            }
            if !c.is_binding() || held_by_both(w, c) {
                continue;
            }
            if c.state == CommitState::Accepted && fresh {
                return Err(format!(
                    "{id} was accepted but {} and {} do not both hold slots {}+{}",
                    c.proposer, c.invitee, c.start, c.len
                ));
            }
            if self.broken.contains(&id) {
                return Err(format!(
                    "{id} is still {} although one side lost it a slot ago",
                    c.state.name()
                ));
            }
            if let Some(who) = lost_silently(w, c) {
                return Err(format!("{who} lost {id} and their day does not say why"));
            }
            self.lost += 1;
            broken.insert(id);
        }
        self.broken = broken;
        let live = w
            .game
            .commitments
            .iter()
            .filter(|(_, c)| !c.state.is_terminal())
            .count();
        self.most_live = self.most_live.max(live);
        self.most_rows = self.most_rows.max(w.game.commitments.len());
        Ok(())
    }

    fn count(&self, state: CommitState) -> usize {
        self.reached.get(state.name()).copied().unwrap_or(0)
    }

    /// Holds the totals against the bounds; the summary line when they fit.
    pub fn finish(&self, b: &PlanBounds) -> Result<String, String> {
        for (what, most, limit) in [
            ("open plans at once", self.most_live, b.max_live),
            ("plan rows", self.most_rows, b.max_kept_rows),
            (
                "shared-plan memories in one head",
                self.most_memories,
                b.max_memories_per_pawn,
            ),
        ] {
            if let Some(limit) = limit {
                if most > limit {
                    return Err(format!("{most} {what}, more than the {limit} allowed"));
                }
            }
        }
        for (state, least) in [
            (CommitState::Accepted, b.accepted_min),
            (CommitState::Completed, b.completed_min),
            (CommitState::Declined, b.declined_min),
        ] {
            let got = self.count(state);
            if got < least {
                return Err(format!(
                    "{}: at least {least} plan(s) expected, found {got}",
                    state.name()
                ));
            }
        }
        Ok(format!(
            "plans: {} asked, {} accepted (all held by both), {} kept, {} failed, {} declined, {} expired, \
             {} lost by one side and settled; at most {} open, {} rows, {} plan memories in one head",
            self.seen.len(),
            self.count(CommitState::Accepted),
            self.count(CommitState::Completed),
            self.count(CommitState::Failed),
            self.count(CommitState::Declined),
            self.count(CommitState::Expired),
            self.lost,
            self.most_live,
            self.most_rows,
            self.most_memories
        ))
    }
}

/// Whether both residents hold the plan at the agreed slots of its day.
fn held_by_both(w: &WorldState, c: &Commitment) -> bool {
    c.parties().into_iter().all(|who| {
        w.game
            .pawns
            .get(who)
            .and_then(|p| p.schedule.as_ref())
            .is_some_and(|s| {
                s.day == c.day
                    && s.reservations()
                        .any(|r| r.commitment == Some(c.id) && r.start == c.start && r.len == c.len)
            })
    })
}

/// A resident who no longer holds the plan and whose day does not list it among what was dropped.
fn lost_silently(w: &WorldState, c: &Commitment) -> Option<EntityId> {
    let what = format!("commitment {} ", c.id);
    c.parties().into_iter().find(|who| {
        w.game
            .pawns
            .get(*who)
            .and_then(|p| p.schedule.as_ref())
            .is_none_or(|s| {
                s.reservations().all(|r| r.commitment != Some(c.id))
                    && !s.dropped.iter().any(|d| d.what.starts_with(&what))
            })
    })
}

/// Every answer and outcome says why, in a sentence.
fn check_reason(c: &Commitment) -> Result<(), String> {
    if c.state == CommitState::Proposed {
        return Ok(());
    }
    let state = c.state.name();
    let Some(reason) = &c.reason else {
        return Err(format!("{} is {state} with no reason", c.id));
    };
    if reason.source == Source::Builtin && !ReasonCode::known_codes().any(|k| k == reason.code) {
        return Err(format!(
            "{} is {state} for '{}', which has no sentence",
            c.id, reason.code
        ));
    }
    let refusal = matches!(c.state, CommitState::Declined | CommitState::Failed);
    let why = reason.param("why").and_then(|v| v.as_str()).unwrap_or("");
    if refusal && why.trim().is_empty() {
        return Err(format!("{} is {state} without saying why", c.id));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
