use super::*;
use crate::testkit::{cmd, town_sim};
use pg_game::canon::Canon;
use pg_game::commands::Command;
use pg_game::id::Kind;
use pg_game::map::Tile;
use pg_game::reason::ReasonCode;
use pg_game::world::TownWorld;

fn pawn(n: u32) -> EntityId {
    EntityId::new(Kind::Pawn, n)
}

/// A free tile near the middle of the test town.
fn meeting_place(sim: &Sim) -> Tile {
    let map = EntityId::new(Kind::Map, 1);
    (0..24 * 18)
        .map(|i| Tile::new(i % 24, i / 24))
        .find(|t| t.x > 8 && t.y > 6 && sim.world().is_passable(map, *t))
        .unwrap()
}

/// The test town just before a boundary, with a plan asked for slot `start`.
fn asked(start: u32, pairs: &[(u32, u32)]) -> Sim {
    let mut sim = town_sim();
    // Plans are made at the first boundary; an ask can be answered from the next one on.
    sim.run_ticks(302).unwrap();
    let at = meeting_place(&sim);
    for (a, b) in pairs {
        sim.submit_now(cmd(Command::DevPropose {
            proposer: pawn(*a),
            invitee: pawn(*b),
            start,
            len: 2,
            at,
            expires_in: 5000,
            reschedulable: false,
        }))
        .unwrap();
    }
    sim
}

/// The first start of the day at which the pair's plan is accepted (the test pawns have duties).
fn accepted_start(a: u32, b: u32) -> u32 {
    (2..46)
        .find(|s| {
            let mut sim = asked(*s, &[(a, b)]);
            sim.run_ticks(800).unwrap();
            let accepted = sim
                .world()
                .game
                .commitments
                .iter()
                .any(|(_, c)| c.state == CommitState::Accepted);
            accepted
        })
        .expect("some slot suits both")
}

#[test]
fn a_watched_day_counts_plans_and_changes_nothing() {
    let start = accepted_start(1, 2);
    let mut plain = asked(start, &[(1, 2), (3, 2)]);
    plain.run_ticks(TICKS_PER_DAY).unwrap();

    let mut sim = asked(start, &[(1, 2), (3, 2)]);
    let mut watch = PlanWatch::default();
    watch.run_day(&mut sim).unwrap();
    assert_eq!(sim.world().state_hash(), plain.world().state_hash());

    // Two plans for one invitee at one time: the earlier is held by both, the later refused with a reason.
    let bounds = PlanBounds {
        max_live: Some(2),
        accepted_min: 1,
        declined_min: 1,
        ..PlanBounds::default()
    };
    let line = watch.finish(&bounds).unwrap();
    assert!(line.contains("2 asked, 1 accepted"), "{line}");
}

#[test]
fn bounds_and_minimums_fail_with_the_numbers() {
    let start = accepted_start(1, 2);
    let mut sim = asked(start, &[(1, 2)]);
    let mut watch = PlanWatch::default();
    watch.run_day(&mut sim).unwrap();
    let why = |b: PlanBounds| watch.finish(&b).unwrap_err();
    assert!(why(PlanBounds {
        max_live: Some(0),
        ..PlanBounds::default()
    })
    .contains("1 open plans at once, more than the 0"));
    assert!(why(PlanBounds {
        max_kept_rows: Some(0),
        ..PlanBounds::default()
    })
    .contains("plan rows"));
    assert!(why(PlanBounds {
        declined_min: 1,
        ..PlanBounds::default()
    })
    .contains("declined: at least 1 plan(s) expected, found 0"));
}

/// A world where plan 1 was just accepted and is held by both.
fn accepted_world() -> WorldState {
    let mut sim = asked(accepted_start(1, 2), &[(1, 2)]);
    sim.run_ticks(800).unwrap();
    sim.world().clone()
}

fn drop_from_invitee(w: &mut WorldState) {
    let s = w
        .game
        .pawns
        .get_mut(pawn(2))
        .and_then(|p| p.schedule.as_mut())
        .unwrap();
    let id = s
        .reservations()
        .find(|r| r.commitment.is_some())
        .map(|r| r.id)
        .unwrap();
    s.remove(id);
}

#[test]
fn a_plan_only_one_side_holds_is_caught_when_accepted() {
    let mut w = accepted_world();
    PlanWatch::default().observe(&w).unwrap();
    drop_from_invitee(&mut w);
    let why = PlanWatch::default().observe(&w).unwrap_err();
    assert!(why.contains("do not both hold"), "{why}");
}

#[test]
fn a_plan_lost_later_must_be_closed_at_the_next_boundary() {
    let mut w = accepted_world();
    let mut watch = PlanWatch::default();
    watch.observe(&w).unwrap();
    drop_from_invitee(&mut w);
    let silent = watch.clone().observe(&w).unwrap_err();
    assert!(silent.contains("does not say why"), "{silent}");
    let day = w
        .game
        .pawns
        .get_mut(pawn(2))
        .unwrap()
        .schedule
        .as_mut()
        .unwrap();
    day.dropped.push(pg_game::schedule::Dropped {
        what: "commitment cmt_1 at slot 9".into(),
        reason: ReasonCode::builtin("commitment_failed", [("why", Canon::str("a duty"))]),
    });
    watch.observe(&w).unwrap();
    let why = watch.clone().observe(&w).unwrap_err();
    assert!(why.contains("one side lost it"), "{why}");

    // Closed with a reason: fine, and counted.
    let id = EntityId::new(Kind::Commitment, 1);
    let reason = ReasonCode::builtin("commitment_no_show", [("why", Canon::str("gone"))]);
    w.game
        .commitments
        .get_mut(id)
        .unwrap()
        .transition(CommitState::Failed, reason)
        .unwrap();
    watch.observe(&w).unwrap();
    assert!(watch
        .finish(&PlanBounds::default())
        .unwrap()
        .contains("1 failed"));
}

#[test]
fn an_outcome_without_an_explanation_is_caught() {
    let id = EntityId::new(Kind::Commitment, 1);
    for (reason, want) in [
        (None, "with no reason"),
        (Some(ReasonCode::simple("no_such_code")), "has no sentence"),
        (
            Some(ReasonCode::simple("commitment_no_show")),
            "without saying why",
        ),
    ] {
        let mut w = accepted_world();
        let c = w.game.commitments.get_mut(id).unwrap();
        c.state = CommitState::Failed;
        c.reason = reason;
        let why = PlanWatch::default().observe(&w).unwrap_err();
        assert!(why.contains(want), "{why}");
    }
}
