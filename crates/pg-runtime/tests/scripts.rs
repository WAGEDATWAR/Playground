//! Script packs under the runtime's determinism machinery: keyframes, rewind and shadow verification
//! rebuild every VM from scratch, so they are the strongest check that scripts keep no hidden state.

use ob_content::{ComponentRegistry, DirPack, Limits};
use pg_core::commands::Command;
use pg_core::content::{load_pack, ContentSet};
use pg_core::id::{EntityId, Kind};
use pg_core::input::{SimInput, StampedInput};
use pg_core::reason::Explain;
use pg_core::sim::Sim;
use pg_core::world::WorldState;
use pg_runtime::inspect::resident_view;
use pg_runtime::keyframes::{
    rewind, verify_span, Keyframe, KeyframeRing, ShadowOutcome, SimFactory, TownFactory,
};
use pg_ui_model::inspector::{tree, ResidentView};
use std::sync::Arc;

fn root(p: &str) -> String {
    format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))
}

fn content_of(dirs: &[&str]) -> Arc<ContentSet> {
    let packs = dirs
        .iter()
        .map(|d| load_pack(&DirPack::new(root(d)), &Limits::default()).unwrap())
        .collect();
    Arc::new(ContentSet::build(packs, ComponentRegistry::builtin()).unwrap())
}

fn content() -> Arc<ContentSet> {
    content_of(&[
        "data/base",
        "packs/cookbook/caffeine",
        "packs/cookbook/evening_legs",
        "packs/cookbook/birthdays",
    ])
}

fn started(factory: &SimFactory) -> Sim {
    let mut sim = factory.new_sim(WorldState::new("Scripts", "script-seed"));
    let cmd = |c| SimInput::Command {
        actor: None,
        cmd: c,
    };
    sim.submit(
        0,
        cmd(Command::DevCreateMap {
            w: 36,
            h: 28,
            style: 1,
        }),
    )
    .unwrap();
    for i in 0..8 {
        sim.submit(
            0,
            cmd(Command::DevSpawnPawn {
                map: EntityId::new(Kind::Map, 1),
                at: None,
                name: format!("P{i}"),
            }),
        )
        .unwrap();
    }
    sim
}

struct Run {
    sim: Sim,
    ring: KeyframeRing,
    log: Vec<StampedInput>,
    logged: usize,
}

fn run(factory: &SimFactory, ticks: u64) -> Run {
    let mut r = Run {
        sim: started(factory),
        ring: KeyframeRing::new(1_800, 32),
        log: Vec::new(),
        logged: 0,
    };
    advance(&mut r, ticks);
    r
}

fn advance(r: &mut Run, ticks: u64) {
    for _ in 0..ticks {
        r.sim.step().unwrap();
        let applied = r.sim.applied_inputs();
        r.log.extend_from_slice(&applied[r.logged..]);
        r.logged = applied.len();
        if r.ring.due(r.sim.world().clock.tick()) {
            r.ring.push(Keyframe::capture(&r.sim, r.log.len()));
        }
    }
}

#[test]
fn shadow_verification_matches_with_scripts_at_every_thread_count() {
    let factory = SimFactory::dev(Some(content()), 1);
    assert!(factory.runs_scripts());
    let r = run(&factory, 3 * 14_400);
    assert!(r.ring.len() >= 20);
    assert!(!r.sim.world().ext.is_empty(), "the packs wrote something");
    let ticks = r.ring.ticks();
    for pair in ticks.windows(2).step_by(5) {
        let (a, b) = (
            r.ring.at_or_before(pair[0]).unwrap(),
            r.ring.at_or_before(pair[1]).unwrap(),
        );
        for threads in [1, 2, 4] {
            let out = verify_span(&factory.with_threads(threads), a, &r.log, b);
            assert_eq!(
                out,
                ShadowOutcome::Match {
                    ticks: b.tick - a.tick
                },
                "{threads} threads"
            );
        }
    }
}

#[test]
fn rewinding_rebuilds_the_scripts_and_reaches_the_same_state() {
    let factory = SimFactory::dev(Some(content()), 2);
    let r = run(&factory, 2 * 14_400);
    let reference = run(&factory, 20_000).sim.world().state_hash();
    let rewound = rewind(&factory, &r.ring, &r.log, 20_000).unwrap();
    assert_eq!(rewound.world().state_hash(), reference);
}

#[test]
fn safe_mode_runs_the_same_world_without_touching_pack_data() {
    let factory = SimFactory::dev(Some(content()), 1);
    let r = run(&factory, 14_400);
    let packs_on = r.sim.world().ext.clone();
    let safe = factory.safe_mode();
    assert!(!safe.runs_scripts());
    let mut sim = safe.restore(r.sim.snapshot());
    sim.run_ticks(14_400).unwrap();
    assert_eq!(sim.world().ext, packs_on);
}

// ---- the tai_chi cookbook pack: an action and a system (Stage 2.7) --------------------------------------------

fn tai_chi_town(factory: &SimFactory) -> Sim {
    let mut sim = factory.new_sim(WorldState::new("Class", "tai-chi-town"));
    sim.submit(
        0,
        SimInput::Command {
            actor: None,
            cmd: Command::GenerateTown {
                w: 48,
                h: 36,
                water: 10,
                residents: 14,
                tone: "standard".into(),
            },
        },
    )
    .unwrap();
    sim
}

fn show(content: &ContentSet, v: &ResidentView, dev: bool) -> String {
    tree(v, &|key, args| content.strings().text("en", key, args), dev).snapshot(None)
}

#[test]
fn the_tai_chi_pack_adds_an_action_and_a_system_and_the_inspector_names_it_for_both() {
    let content = content_of(&["data/base", "packs/cookbook/tai_chi"]);
    let mut sim = tai_chi_town(&SimFactory::dev(Some(Arc::clone(&content)), 1));
    // Noon of the second day: morning class is over.
    let mut done = std::collections::BTreeMap::<String, i64>::new();
    let mut problems = Vec::new();
    for _ in 0..14_400 + 7_200 {
        for e in sim.step().unwrap().events {
            if e.kind.starts_with("script.") {
                problems.push(e);
            } else if e.kind == "task.done"
                && e.detail.get("action").and_then(|a| a.as_str()) == Some("tai_chi.practise")
            {
                let pawn = e.detail.get("pawn").and_then(|p| p.as_str()).unwrap();
                *done.entry(pawn.to_owned()).or_default() += 1;
            }
        }
    }
    assert!(problems.is_empty(), "{problems:?}");
    assert!(!done.is_empty(), "somebody practised");
    let ids: Vec<EntityId> = sim.world().game.pawns.iter().map(|(id, _)| id).collect();
    let (mut teachers, mut others) = (0, 0);
    for id in ids {
        let v = resident_view(&mut sim, id).unwrap();
        let [poise] = v.pack_components.as_slice() else {
            panic!("one pack component, got {:?}", v.pack_components);
        };
        assert_eq!(poise.component, "tai_chi.poise");
        assert_eq!(
            poise.changed_by,
            ["system tai_chi.settle", "event task.done"]
        );
        let field = |n: &str| poise.fields.iter().find(|(f, _)| f == n).unwrap().1;
        assert_eq!(
            field("sessions"),
            done.get(&id.to_string()).copied().unwrap_or(0),
            "{id}: every finished session was counted once"
        );
        let text = show(&content, &v, true);
        if v.occupation.as_deref() != Some("tai_chi.occupation.teacher") {
            others += 1;
            assert!(v.plan.iter().all(|r| r.pack.is_none()), "{:?}", v.plan);
            assert!(!text.contains("(from the tai_chi pack)"), "{text}");
            continue;
        }
        teachers += 1;
        assert!(v
            .plan
            .iter()
            .any(|r| r.action == "tai_chi.practise" && r.pack.as_deref() == Some("tai_chi")));
        assert!(
            field("calm") > 0 && field("calm") < field("sessions") * 120,
            "sessions calm and the settle system wears it off: {poise:?}"
        );
        for want in [
            "Tai chi teacher, feeling",
            "tai_chi.practise (from the tai_chi pack)",
            "(changed by system tai_chi.settle, event task.done)",
            "proposed a plan now, commitment.accept_modifier:",
        ] {
            assert!(text.contains(want), "missing {want:?} in\n{text}");
        }
        // Players see where an action comes from; the numbers are for developer mode.
        let plain = show(&content, &v, false);
        assert!(plain.contains("(from the tai_chi pack)") && !plain.contains("tai_chi.poise"));
    }
    assert!(teachers > 0 && others > 0, "{teachers} and {others}");
}

#[test]
fn a_plan_answer_that_the_tai_chi_pack_moved_is_attributed_in_the_inspector() {
    let content = content_of(&["data/base", "packs/cookbook/tai_chi"]);
    let factory = SimFactory::dev(Some(Arc::clone(&content)), 1);
    let mut sim = tai_chi_town(&factory);
    sim.run_ticks(14_400 + 6_000).unwrap();
    let teacher = sim
        .world()
        .game
        .pawns
        .iter()
        .find(|(_, p)| {
            p.occupation
                .as_ref()
                .is_some_and(|o| o.template == "tai_chi_teacher")
        })
        .map(|(id, _)| id)
        .expect("a teacher");
    let expected = |sim: &mut Sim, asker: EntityId| {
        sim.explain_hooks_about(teacher, asker)
            .first()
            .map(|e| e.resolved)
    };
    let asker = sim
        .world()
        .game
        .relationships
        .of(teacher)
        .find_map(|r| r.key.other(teacher))
        .expect("the teacher knows somebody");
    // Make them enemies: without the pack the answer would be no.
    let mut snap = sim.snapshot();
    let mut rel = snap
        .world
        .game
        .relationships
        .get(asker, teacher)
        .unwrap()
        .clone();
    let line = content
        .game()
        .relationships
        .as_ref()
        .unwrap()
        .commitment
        .decline_below;
    rel.affinity = line - 5;
    snap.world.game.relationships.set(rel);
    let answer = |factory: &SimFactory| {
        let mut sim = factory.restore(snap.clone());
        let moved = expected(&mut sim, asker);
        let now = sim.world().clock.tick();
        let at = sim.world().game.pawns.get(teacher).unwrap().position.tile;
        sim.submit(
            now,
            SimInput::Command {
                actor: None,
                cmd: Command::DevPropose {
                    proposer: asker,
                    invitee: teacher,
                    start: 44,
                    len: 1,
                    at,
                    expires_in: 14_400,
                    reschedulable: true,
                },
            },
        )
        .unwrap();
        sim.run_ticks(310).unwrap();
        let state = sim
            .world()
            .game
            .commitments
            .iter()
            .map(|(_, c)| c)
            .filter(|c| c.proposer == asker && c.invitee == teacher)
            .last()
            .map(|c| (c.state.name(), c.reason.as_ref().unwrap().explain()))
            .unwrap();
        (sim, moved, state)
    };
    let (mut with, moved, (state, why)) = answer(&factory);
    let moved = moved.expect("the pack answers about this pair");
    assert!(moved > 5, "calm enough to matter: {moved}");
    assert!(!why.contains("bad terms"), "{state}: {why}");
    for who in [teacher, asker] {
        let v = resident_view(&mut with, who).unwrap();
        let [a] = v.plan_answers.as_slice() else {
            panic!("{state} ({why}): {:?}", v.plan_answers);
        };
        assert_eq!(a.state, "accepted");
        assert!(a.shift > 5);
        assert_eq!(a.packs, [("tai_chi".to_owned(), a.shift)]);
        let text = show(&content, &v, true);
        assert!(
            text.contains(&format!(
                "accepted: packs moved the answer by {0} (by tai_chi {0})",
                a.shift
            )),
            "{text}"
        );
    }
    let (_, none, (state, why)) = answer(&factory.safe_mode());
    assert_eq!((none, state), (None, "declined"));
    assert!(why.contains("bad terms"), "{why}");
}

#[test]
fn the_tai_chi_town_shadow_verifies_rewinds_and_runs_in_safe_mode() {
    let factory = SimFactory::dev(
        Some(content_of(&["data/base", "packs/cookbook/tai_chi"])),
        1,
    );
    let ticks = 14_400 + 7_200;
    let mut r = Run {
        sim: tai_chi_town(&factory),
        ring: KeyframeRing::new(1_800, 32),
        log: Vec::new(),
        logged: 0,
    };
    advance(&mut r, ticks);
    assert!(!r.sim.world().ext.is_empty(), "the pack wrote something");
    let at = r.ring.ticks();
    for (pair, threads) in at.windows(2).zip([1, 2, 4].into_iter().cycle()) {
        let (a, b) = (
            r.ring.at_or_before(pair[0]).unwrap(),
            r.ring.at_or_before(pair[1]).unwrap(),
        );
        let out = verify_span(&factory.with_threads(threads), a, &r.log, b);
        assert_eq!(
            out,
            ShadowOutcome::Match {
                ticks: b.tick - a.tick
            },
            "{threads} threads from {}",
            a.tick
        );
    }
    let rewound = rewind(&factory, &r.ring, &r.log, ticks - 700).unwrap();
    let mut again = tai_chi_town(&factory);
    again.run_ticks(ticks - 700).unwrap();
    assert_eq!(rewound.world().state_hash(), again.world().state_hash());
    // With scripts off, the teachers' action is gone and the town carries on; the pack's data stays as it was.
    let kept = r.sim.world().ext.clone();
    let mut safe = factory.safe_mode().restore(r.sim.snapshot());
    safe.run_ticks(14_400).unwrap();
    assert_eq!(safe.world().ext, kept);
    assert_eq!(safe.world().game.pawns.len(), 14);
}
