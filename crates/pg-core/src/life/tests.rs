use super::*;
use crate::action::ActionRegistry;
use crate::commands::Command;
use crate::content::{load_pack, ContentSet};
use crate::id::Kind;
use crate::input::SimInput;
use crate::map::MapKind;
use crate::pawn::{Route, Step, Task};
use crate::sim::{Sim, TownSim};
use crate::social::Memory;
use crate::time::DayClock;
use crate::world::TownWorld;
use ob_content::{ComponentRegistry, DirPack, Limits};

fn content() -> Arc<ContentSet> {
    let dir = format!("{}/../../data/base", env!("CARGO_MANIFEST_DIR"));
    let pack = load_pack(&DirPack::new(dir), &Limits::default()).unwrap_or_else(|r| panic!("{r}"));
    Arc::new(ContentSet::build(vec![pack], ComponentRegistry::builtin()).unwrap())
}

fn data() -> Arc<GameData> {
    Arc::new(content().game().clone())
}

/// A system that does nothing, to switch the built-in behaviour off in a test.
struct Off(&'static str);

impl System<Playground> for Off {
    fn id(&self) -> &str {
        self.0
    }
    fn run(&mut self, _ctx: &mut TickCtx<'_>) {}
}

fn life_pipeline() -> Pipeline {
    let mut pipeline = Pipeline::new();
    for slot in [
        SystemSlot::DayPlanner,
        SystemSlot::Commitment,
        SystemSlot::ReservationActivator,
        SystemSlot::TaskPlanner,
        SystemSlot::Movement,
        SystemSlot::Activity,
    ] {
        pipeline.set_builtin(slot, Box::new(Off(slot.name())));
    }
    pipeline.set_builtin(
        SystemSlot::Needs,
        Box::new(NeedsSystem::new(
            data(),
            Arc::new(ActionRegistry::builtin()),
        )),
    );
    pipeline.set_builtin(SystemSlot::Mood, Box::new(MoodSystem::new(data())));
    pipeline
}

/// A map with `n` pawns standing still and only the needs and mood systems installed (no plans), so a
/// test sees what the needs system does and nothing else.
fn quiet(n: usize) -> (Sim, Vec<EntityId>) {
    let mut w = WorldState::new("Life", "life-seed");
    let m = w.create_map(MapKind::Overworld, 16, 16).unwrap();
    let ids = (0..n)
        .map(|i| {
            w.spawn_pawn(&format!("P{i}"), m, Tile::new(2 + 2 * i as i32, 2))
                .unwrap()
        })
        .collect();
    (Sim::new(w, life_pipeline()), ids)
}

/// Runs `minutes` game minutes and returns the events (kind, detail) that were emitted.
fn run_minutes(sim: &mut Sim, minutes: u64) -> Vec<(String, Canon)> {
    let mut events = Vec::new();
    for _ in 0..minutes * TICKS_PER_GAME_MINUTE {
        let report = sim.step().unwrap();
        events.extend(report.events.into_iter().map(|e| (e.kind, e.detail)));
    }
    events
}

fn count(events: &[(String, Canon)], kind: &str) -> usize {
    events.iter().filter(|(k, _)| k == kind).count()
}

fn pawn(sim: &Sim, id: EntityId) -> &crate::pawn::Pawn {
    sim.world().game.pawns.get(id).unwrap()
}

/// Edits the world of a running sim through its snapshot (tests only).
fn set_world(sim: &mut Sim, f: impl FnOnce(&mut WorldState)) {
    let mut snap = sim.snapshot();
    f(&mut snap.world);
    snap.world.rebuild_derived();
    *sim = Sim::restore(snap, life_pipeline());
}

fn set_need(sim: &mut Sim, id: EntityId, need: &str, v: i32) {
    set_world(sim, |w| {
        w.game
            .pawns
            .get_mut(id)
            .unwrap()
            .needs
            .insert(need.into(), v);
    });
}

fn performing(action: &str) -> Task {
    Task {
        reservation: 1,
        action: ob_content::ActionId::new(action).unwrap(),
        steps: vec![Step::PerformUntil(u64::MAX)],
        current: 0,
        moving: false,
        interruptible: true,
    }
}

#[test]
fn any_sixty_minutes_add_up_to_exactly_the_hourly_rate() {
    for rate in [0u32, 1, 35, 55, 66, 100, 450, 1000] {
        for start in [0u64, 1, 7, 59, 60, 1439, 100_000] {
            let total: i32 = (start..start + 60).map(|m| per_minute(m, rate)).sum();
            assert_eq!(total, rate as i32, "rate {rate} from minute {start}");
        }
    }
    assert_eq!(decay_rate(55, 1200, false), 55);
    assert_eq!(decay_rate(55, 1200, true), 66);
    assert_eq!(decay_rate(50, 1300, true), 65);
}

#[test]
fn new_pawns_get_their_needs_a_home_and_steady_decay_and_walking_is_hungrier() {
    let (mut sim, ids) = quiet(2);
    let d = data();
    let [a, b] = [ids[0], ids[1]];
    set_world(&mut sim, |w| {
        w.game.pawns.get_mut(b).unwrap().route = Some(Route::to(Tile::new(9, 9)));
    });
    run_minutes(&mut sim, 60);
    let (pa, pb) = (pawn(&sim, a), pawn(&sim, b));
    assert_eq!(
        pa.home_tile,
        Some(Tile::new(2, 2)),
        "home defaults to where the pawn started"
    );
    // Exactly one hour at the data's rates: 55, 50 and 35 points an hour at rest.
    assert_eq!(pa.needs["hunger"], d.needs["hunger"].start - 55);
    assert_eq!(pa.needs["energy"], d.needs["energy"].start - 50);
    assert_eq!(pa.needs["social"], d.needs["social"].start - 35);
    // Walking costs 20 percent and 30 percent more hunger and energy, and the same social.
    assert_eq!(pb.needs["hunger"], d.needs["hunger"].start - 66);
    assert_eq!(pb.needs["energy"], d.needs["energy"].start - 65);
    assert_eq!(pb.needs["social"], d.needs["social"].start - 35);
}

#[test]
fn a_need_raises_urgent_then_critical_once_each_and_asks_for_a_replan() {
    let (mut sim, ids) = quiet(1);
    let id = ids[0];
    set_need(&mut sim, id, "hunger", 305);
    let events = run_minutes(&mut sim, 5);
    assert_eq!(
        count(&events, "need.urgent"),
        0,
        "still above urgent after 5 minutes"
    );
    let events = run_minutes(&mut sim, 5);
    assert_eq!(count(&events, "need.urgent"), 1, "{events:?}");
    let p = pawn(&sim, id);
    assert!(p
        .replan
        .as_ref()
        .is_some_and(|r| r.why.contains("hunger became urgent")));
    assert_eq!(p.mood, "uneasy");
    assert_eq!(
        p.capacities.manipulation, 900,
        "urgent hunger fumbles a little"
    );
    set_world(&mut sim, |w| {
        let p = w.game.pawns.get_mut(id).unwrap();
        p.replan = None;
        p.needs.insert("hunger".into(), 105);
    });
    let events = run_minutes(&mut sim, 10);
    assert_eq!(count(&events, "need.critical"), 1, "{events:?}");
    assert_eq!(
        count(&events, "need.urgent"),
        0,
        "already below urgent: not raised again"
    );
    let p = pawn(&sim, id);
    assert!(p
        .replan
        .as_ref()
        .is_some_and(|r| r.why.contains("critical")));
    assert_eq!(
        (
            p.capacities.manipulation,
            p.capacities.moving,
            p.capacities.consciousness
        ),
        (600, 750, 1000),
        "critical hunger is worse but does not knock a pawn out"
    );
}

#[test]
fn an_exhausted_pawn_collapses_in_place_recovers_slowly_and_does_not_flicker() {
    let (mut sim, ids) = quiet(1);
    let id = ids[0];
    set_world(&mut sim, |w| {
        let p = w.game.pawns.get_mut(id).unwrap();
        p.needs.insert("energy".into(), 82);
        p.task = Some(performing("idle_at"));
        p.route = Some(Route::to(Tile::new(9, 9)));
    });
    let events = run_minutes(&mut sim, 3);
    assert_eq!(count(&events, "pawn.collapsed"), 1, "{events:?}");
    let p = pawn(&sim, id);
    assert!(!p.capacities.can_act() && p.task.is_none() && p.route.is_none());
    assert_eq!(p.capacities.consciousness, 300);
    // While collapsed it recovers at the rest rate minus the decay (+50 an hour): back to "urgent" takes
    // about three and a half hours, and until then it stays down rather than flickering at the threshold.
    let events = run_minutes(&mut sim, 120);
    assert_eq!(count(&events, "pawn.recovered"), 0);
    assert!(!pawn(&sim, id).capacities.can_act());
    let mut woke = None;
    for minute in 0..180 {
        let events = run_minutes(&mut sim, 1);
        if count(&events, "pawn.recovered") == 1 {
            woke = Some(minute);
            break;
        }
    }
    assert!(woke.is_some(), "it recovered within the next three hours");
    let p = pawn(&sim, id);
    assert!(p.capacities.can_act());
    assert!(
        p.needs["energy"] >= 250,
        "woke at the urgent level: {}",
        p.needs["energy"]
    );
    assert!(p.replan.as_ref().is_some());
}

#[test]
fn performing_a_restoring_action_restores_and_company_actions_need_company() {
    let (mut sim, ids) = quiet(3);
    let [a, b, c] = [ids[0], ids[1], ids[2]];
    set_need(&mut sim, a, "hunger", 300);
    set_world(&mut sim, |w| {
        w.game.pawns.get_mut(a).unwrap().task = Some(performing("eat"));
        w.game.pawns.get_mut(b).unwrap().task = Some(performing("socialise"));
        w.game.pawns.get_mut(c).unwrap().task = Some(performing("socialise"));
    });
    run_minutes(&mut sim, 60);
    let d = data();
    let start = |need: &str| d.needs[need].start;
    // Eating: +700 an hour, -55 decay.
    assert_eq!(pawn(&sim, a).needs["hunger"], 300 + 645);
    // b and c stand two tiles apart (within company range): +300 -35.
    assert_eq!(pawn(&sim, b).needs["social"], start("social") + 265);
    assert_eq!(pawn(&sim, c).needs["social"], start("social") + 265);
    // Alone, the same action restores nothing.
    let (mut alone, ids) = quiet(1);
    set_world(&mut alone, |w| {
        w.game.pawns.get_mut(ids[0]).unwrap().task = Some(performing("socialise"));
    });
    run_minutes(&mut alone, 60);
    assert_eq!(pawn(&alone, ids[0]).needs["social"], start("social") - 35);
}

fn memory(sev: u8, impact: i32, tick: u64, n: u32) -> Memory {
    Memory::new(
        EntityId::new(Kind::Memory, n),
        "conversation",
        tick,
        vec![],
        sev,
        impact,
        60,
    )
}

#[test]
fn the_mood_rule_table_decides_in_order_and_starting_memories_do_not_count() {
    let (mut sim, ids) = quiet(1);
    let id = ids[0];
    let settle = |sim: &mut Sim| {
        run_minutes(sim, 1);
        pawn(sim, id).mood.clone()
    };
    set_world(&mut sim, |w| {
        let p = w.game.pawns.get_mut(id).unwrap();
        for n in ["hunger", "energy", "social"] {
            p.needs.insert(n.into(), 900);
        }
    });
    assert_eq!(settle(&mut sim), "content");
    // Social critical beats everything below it in the table.
    set_need(&mut sim, id, "social", 100);
    assert_eq!(settle(&mut sim), "lonely");
    // An urgent need makes a pawn uneasy; a bad memory beats that.
    set_need(&mut sim, id, "social", 900);
    set_need(&mut sim, id, "hunger", 200);
    assert_eq!(settle(&mut sim), "uneasy");
    let now = sim.world().clock.tick();
    set_world(&mut sim, |w| {
        w.game
            .pawns
            .get_mut(id)
            .unwrap()
            .memories
            .push(memory(3, -20, now, 1)); // importance 90
    });
    assert_eq!(settle(&mut sim), "sad", "a moderate bad memory");
    set_world(&mut sim, |w| {
        w.game
            .pawns
            .get_mut(id)
            .unwrap()
            .memories
            .push(memory(5, -40, now, 2)); // importance 250
    });
    assert_eq!(settle(&mut sim), "upset", "a strong one outranks it");
    // Six game hours later the memories no longer count.
    run_minutes(&mut sim, 6 * 60 + 1);
    assert_ne!(pawn(&sim, id).mood, "upset");
    // A good recent memory cheers a pawn whose needs are fine.
    set_world(&mut sim, |w| {
        let p = w.game.pawns.get_mut(id).unwrap();
        p.memories.clear();
        for n in ["hunger", "energy", "social"] {
            p.needs.insert(n.into(), 900);
        }
    });
    let now = sim.world().clock.tick();
    set_world(&mut sim, |w| {
        w.game
            .pawns
            .get_mut(id)
            .unwrap()
            .memories
            .push(memory(4, 30, now, 3)); // importance 160
    });
    assert_eq!(settle(&mut sim), "cheerful");
    // A memory from before the world began (tick 0) moves nobody.
    set_world(&mut sim, |w| {
        let p = w.game.pawns.get_mut(id).unwrap();
        p.memories.clear();
        p.memories.push(memory(4, 30, 0, 4));
    });
    assert_eq!(settle(&mut sim), "content");
}

#[test]
fn a_pawn_with_nothing_to_do_for_hours_gets_bored_and_a_busy_one_does_not() {
    let (mut sim, ids) = quiet(2);
    let [idle, busy] = [ids[0], ids[1]];
    // A little under 600 so "content" does not apply, and above urgent so nothing else does.
    for p in [idle, busy] {
        for n in ["hunger", "energy", "social"] {
            set_need(&mut sim, p, n, 640);
        }
    }
    set_world(&mut sim, |w| {
        w.game.pawns.get_mut(busy).unwrap().task = Some(performing("idle_at"));
    });
    run_minutes(&mut sim, 2 * 60);
    assert_eq!(pawn(&sim, idle).mood, "neutral");
    run_minutes(&mut sim, 90);
    assert_eq!(pawn(&sim, idle).mood, "bored", "idle for over three hours");
    assert_eq!(pawn(&sim, busy).mood, "neutral");
    assert!(pawn(&sim, busy).idle_since.is_none());
}

fn input(c: Command) -> SimInput {
    SimInput::Command {
        actor: None,
        cmd: c,
    }
}

fn submit_town(sim: &mut Sim, pawns: usize, style: u8) {
    sim.submit(
        0,
        input(Command::DevCreateMap {
            w: 40,
            h: 30,
            style,
        }),
    )
    .unwrap();
    for i in 0..pawns {
        sim.submit(
            0,
            input(Command::DevSpawnPawn {
                map: EntityId::new(Kind::Map, 1),
                at: None,
                name: format!("P{i}"),
            }),
        )
        .unwrap();
    }
}

fn dev_town(pawns: usize, seed: &str) -> Sim {
    let mut sim = Sim::with_dev_systems(WorldState::new("Dev", seed)).with_content(content());
    submit_town(&mut sim, pawns, 1);
    sim
}

#[test]
fn the_plan_source_adds_the_days_routine_and_an_urgent_need_is_wanted_at_once() {
    let mut sim = dev_town(1, "plan");
    sim.run_ticks(12).unwrap();
    let id = EntityId::new(Kind::Pawn, 1);
    let plans = LifePlanSource::new(data());
    let w = sim.world();
    let slot = w.game.settings.slot_minutes.get();
    let inputs = plans.inputs(w, id, 0);
    let of =
        |n: &str| -> Vec<&UrgentNeed> { inputs.urgent.iter().filter(|u| u.need == n).collect() };
    // Three meals, two sleeps and three chances to be with people, each in its window and at its place.
    assert_eq!(
        (of("hunger").len(), of("energy").len(), of("social").len()),
        (3, 2, 3)
    );
    let breakfast = of("hunger")[0];
    assert_eq!(breakfast.action.as_str(), "eat");
    assert_eq!(
        (breakfast.earliest, breakfast.predicted_slot),
        (390 / slot, 540 / slot + 1)
    );
    assert_eq!(
        breakfast.len, 2,
        "40 minutes of eating is two 30-minute slots"
    );
    let home = w.game.pawns.get(id).unwrap().position.tile;
    assert_eq!(
        breakfast.params.get("at"),
        Some(&home.to_canon()),
        "meals are at home"
    );
    let night = of("energy")[0];
    assert_eq!(
        (night.action.as_str(), night.earliest, night.len),
        ("sleep", 0, 12)
    );
    assert_eq!(of("social")[0].action.as_str(), "socialise");
    // Planning later in the day leaves out the windows that are behind the pawn.
    let mut late = w.clone();
    late.clock = crate::time::Clock::from_tick(14 * 60 * TICKS_PER_GAME_MINUTE);
    let later = plans.inputs(&late, id, 0);
    assert!(later.urgent.iter().filter(|u| u.need == "hunger").count() < 3);
    // A need that is already urgent is wanted at once, on top of the routine.
    let mut w2 = w.clone();
    w2.game
        .pawns
        .get_mut(id)
        .unwrap()
        .needs
        .insert("hunger".into(), 120);
    let now_slot = w2.clock.minute_of_day() / slot;
    let inputs = plans.inputs(&w2, id, 0);
    let hungry: Vec<_> = inputs
        .urgent
        .iter()
        .filter(|u| u.need == "hunger")
        .collect();
    assert_eq!(hungry.len(), 4);
    assert!(hungry
        .iter()
        .any(|u| (u.earliest, u.predicted_slot) == (now_slot, now_slot)));
}

#[test]
fn residents_look_after_themselves_over_several_days() {
    // The dev town has a pond, roads and one-tile passages; pawns that stand still do not trap each other
    // (pawn-aware routing, S-018), so six residents eat, sleep and never collapse.
    let mut sim = dev_town(6, "look-after");
    let mut lowest = (1000, 1000, 1000);
    let (mut collapsed, mut ate, mut slept) = (0, 0, 0);
    for _ in 0..(4 * 1440) {
        for _ in 0..TICKS_PER_GAME_MINUTE {
            let r = sim.step().unwrap();
            for e in &r.events {
                match e.kind.as_str() {
                    "pawn.collapsed" => collapsed += 1,
                    "task.started" => match e.detail.get("action").and_then(Canon::as_str) {
                        Some("eat") => ate += 1,
                        Some("sleep") => slept += 1,
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        for (_, p) in sim.world().game.pawns.iter() {
            let g = |n: &str| p.needs.get(n).copied().unwrap_or(1000);
            lowest = (
                lowest.0.min(g("hunger")),
                lowest.1.min(g("energy")),
                lowest.2.min(g("social")),
            );
        }
    }
    assert_eq!(
        collapsed, 0,
        "nobody collapsed; lowest (hunger, energy, social) = {lowest:?}"
    );
    assert!(
        ate >= 45 && slept >= 24,
        "everyone ate and slept most days: ate {ate}, slept {slept}"
    );
    assert!(lowest.0 > 0 && lowest.1 > 0, "lowest {lowest:?}");
}

#[test]
fn life_is_deterministic_and_survives_a_snapshot() {
    let build = || {
        let mut s = Sim::new(WorldState::new("Dev", "determinism"), Pipeline::new())
            .with_content(content());
        submit_town(&mut s, 5, 1);
        s
    };
    let mut whole = build();
    whole.run_ticks(16_000).unwrap();
    let mut again = build();
    again.run_ticks(16_000).unwrap();
    assert_eq!(whole.world().state_hash(), again.world().state_hash());
    let mut first = build();
    first.run_ticks(7_000).unwrap();
    let mut resumed = Sim::restore(first.snapshot(), Pipeline::new()).with_content(content());
    resumed.run_ticks(9_000).unwrap();
    assert_eq!(resumed.world().state_hash(), whole.world().state_hash());
}

#[test]
fn the_places_resolve_sensibly_and_the_plaza_is_near_the_middle() {
    let mut sim = dev_town(1, "places");
    sim.run_ticks(2).unwrap();
    let w = sim.world();
    let id = EntityId::new(Kind::Pawn, 1);
    let map = EntityId::new(Kind::Map, 1);
    let middle = plaza(w, map).unwrap();
    assert!(w.is_passable(map, middle));
    assert!(middle.manhattan(Tile::new(20, 15)) <= 8, "{middle}");
    assert_eq!(resolve_place(w, id, PlaceKind::Gathering, 0), Some(middle));
    assert_eq!(
        resolve_place(w, id, PlaceKind::Home, 0),
        Some(w.game.pawns.get(id).unwrap().position.tile)
    );
    for kind in PlaceKind::ALL {
        assert!(resolve_place(w, id, kind, 3).is_some(), "{kind:?}");
    }
    assert!(resolve_place(w, EntityId::new(Kind::Pawn, 99), PlaceKind::Home, 0).is_none());
}

fn generated(seed: &str) -> Sim {
    let mut sim = Sim::with_dev_systems(WorldState::new("Gen", seed)).with_content(content());
    sim.submit(
        0,
        input(Command::GenerateTown {
            w: 48,
            h: 36,
            water: 15,
            residents: 8,
            tone: "standard".into(),
        }),
    )
    .unwrap();
    sim.run_ticks(2).unwrap();
    sim
}

#[test]
fn a_game_world_runs_the_real_systems_and_none_of_the_scaffolding() {
    // DF-001: the scaffolding day counter changed saved state and emitted a developer event; with game data
    // loaded it is gone, while a world with no content keeps it (the developer tools and tests use that).
    let mut sim = generated("no-scaffolding");
    assert!(!sim.pipeline().order().iter().any(|s| s.starts_with("dev.")));
    sim.run_ticks(crate::time::TICKS_PER_DAY).unwrap();
    assert_eq!(sim.world().game.probe.days, 0);
    let bare = Sim::with_dev_systems(WorldState::new("Bare", "bare"));
    assert!(bare.pipeline().order().iter().any(|s| s == "dev.day"));
}

#[test]
fn occupations_drive_the_days_duties_and_leisure_and_the_habit_stays_in_range() {
    let sim = generated("occupations");
    let w = sim.world();
    let plans = LifePlanSource::new(data());
    let mut worked = 0;
    for (id, p) in w.game.pawns.iter() {
        let Some(occ) = p.occupation.as_ref() else {
            continue;
        };
        let def = data().occupations.get(&occ.template).cloned().unwrap();
        let a = plans.inputs(w, id, 0);
        assert_eq!(a.duties.len(), def.duties.len(), "{}", occ.template);
        assert!(a.duties.iter().all(|d| d.len >= 1 && d.min_len <= d.len));
        assert_eq!(a.open_weight, def.open_weight);
        let slot = w.game.settings.slot_minutes.get();
        for (d, t) in a.duties.iter().zip(&def.duties) {
            let (lo, hi) = (
                i64::from((t.start - t.shift_earlier.min(t.start)) / slot),
                i64::from((t.start + t.shift_later) / slot),
            );
            let got = i64::from(d.start);
            assert!(
                (lo..=hi).contains(&got),
                "duty start {got} outside {lo}..={hi}"
            );
        }
        // The habit is the same every day and for every call.
        let b = plans.inputs(w, id, 5);
        let starts = |i: &PlanInputs| i.duties.iter().map(|d| d.start).collect::<Vec<_>>();
        assert_eq!(starts(&a), starts(&b));
        assert_eq!(a, plans.inputs(w, id, 0));
        worked += 1;
    }
    assert!(worked >= 4, "a generated town has working residents");
}

#[test]
fn different_variations_spread_duty_starts_across_the_allowed_shift() {
    let sim = generated("habits");
    let w = sim.world();
    let d = data();
    let (id, def) = w
        .game
        .pawns
        .iter()
        .find_map(|(id, p)| {
            let o = p.occupation.as_ref()?;
            let def = d.occupations.get(&o.template)?;
            def.duties
                .iter()
                .any(|t| t.shift_earlier + t.shift_later >= 60)
                .then_some((id, def.clone()))
        })
        .expect("some occupation can shift by an hour");
    let early = occupation_inputs(w, id, 0, 0, &def);
    let late = occupation_inputs(w, id, 0, 999, &def);
    assert!(
        early
            .duties
            .iter()
            .zip(&late.duties)
            .any(|(a, b)| a.start < b.start),
        "an early bird starts before a late riser"
    );
    assert!(early
        .duties
        .iter()
        .zip(&late.duties)
        .all(|(a, b)| a.start <= b.start));
}

#[test]
fn a_pawn_without_an_occupation_falls_back_and_an_unknown_pawn_gets_nothing() {
    let mut sim = generated("fallback");
    let id = sim.world().game.pawns.iter().next().unwrap().0;
    set_world(&mut sim, |w| {
        if let Some(p) = w.game.pawns.get_mut(id) {
            p.occupation = None;
        }
    });
    let plans = LifePlanSource::new(data());
    let w = sim.world();
    let inputs = plans.inputs(w, id, 0);
    assert!(
        inputs.urgent.iter().any(|u| u.need == "hunger"),
        "the routine of meals still applies"
    );
    let none = plans.inputs(w, EntityId::new(Kind::Pawn, 9999), 0);
    assert!(none.duties.is_empty() && none.urgent.is_empty());
}

fn gathering_leisure(def: &crate::gamedata::OccupationDef) -> crate::gamedata::LeisureDef {
    def.leisure
        .iter()
        .find(|l| l.place == crate::gamedata::PlaceKind::Gathering)
        .cloned()
        .expect("every base occupation has a gathering option")
}

#[test]
fn leisure_weights_follow_needs_and_mood_and_say_why() {
    let sim = generated("leisure-weights");
    let d = data();
    let (id, def) = sim
        .world()
        .game
        .pawns
        .iter()
        .find_map(|(id, p)| {
            let o = p.occupation.as_ref()?;
            Some((id, d.occupations.get(&o.template)?.clone()))
        })
        .expect("a resident with an occupation");
    let base = gathering_leisure(&def);
    let mut w = sim.world().clone();
    let set = |w: &mut WorldState, social: i32, mood: &str| {
        let p = w.game.pawns.get_mut(id).unwrap();
        p.needs.insert("social".into(), social);
        p.mood = mood.into();
    };
    // Well supplied and content: the data's own weight, nothing to explain.
    set(&mut w, 900, "content");
    let (weight, because) = leisure_weight(&w, id, &base);
    assert_eq!((weight, because.as_str()), (base.weight, ""));
    // Short of company: the need factor applies and the reason names it.
    set(&mut w, 100, "content");
    let (weight, because) = leisure_weight(&w, id, &base);
    assert!(weight > base.weight, "{weight} vs {}", base.weight);
    assert!(because.contains("social is low"), "{because}");
    // Lonely as well: both factors multiply.
    set(&mut w, 100, "lonely");
    let (both, because) = leisure_weight(&w, id, &base);
    assert!(both > weight, "{both} vs {weight}");
    assert!(because.contains("feeling lonely"), "{because}");
}

#[test]
fn the_time_window_becomes_start_slots_and_permille_reads_naturally() {
    let sim = generated("leisure-window");
    let d = data();
    let (id, def) = sim
        .world()
        .game
        .pawns
        .iter()
        .find_map(|(id, p)| {
            let o = p.occupation.as_ref()?;
            Some((id, d.occupations.get(&o.template)?.clone()))
        })
        .unwrap();
    let inputs = occupation_inputs(sim.world(), id, 0, 0, &def);
    let slot_minutes = sim.world().game.settings.slot_minutes.get();
    let gathering = gathering_leisure(&def);
    let until = gathering.until.expect("the base data limits the evening");
    let option = inputs
        .leisure
        .iter()
        .find(|o| o.latest != u32::MAX)
        .expect("a windowed option");
    assert_eq!(option.latest, until / slot_minutes - option.len);
    assert_eq!(permille_text(2500), "2.5");
    assert_eq!(permille_text(3000), "3");
    assert_eq!(permille_text(1250), "1.25");
}
