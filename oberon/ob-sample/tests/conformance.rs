//! The sample game passes the conformance suite, using only `ob-*` crates.

use ob_conformance::{check, Subject, CHECKS};
use ob_kernel::canon::ToCanon;
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::replay::ReplayLog;
use ob_kernel::sim::Sim;
use ob_sample::{Command, Orchard, OrchardWorld, Sky, TICKS_PER_DAY};

fn plant(sort: &str) -> SimInput<Orchard> {
    SimInput::Command {
        actor: None,
        cmd: Command::Plant { sort: sort.into() },
    }
}

fn subject(seed: &str) -> Subject<Orchard> {
    Subject {
        seed: seed.into(),
        content: None,
        inputs: vec![
            (0, plant("apple")),
            (70, plant("pear")),
            (70, plant("")),
            (500, plant("plum")),
        ],
        extra: (5 * TICKS_PER_DAY + 7, plant("quince")),
        ticks: 20 * TICKS_PER_DAY,
        untouched: &[],
        settle: |_| {},
    }
}

#[test]
fn the_sample_game_conforms() {
    for seed in ["apples", "pears", ""] {
        assert_eq!(check(&subject(seed)), Ok(CHECKS.len()), "seed {seed:?}");
    }
}

/// Its calendar has nothing in common with Playground's: no minutes or slots, and seasons of different lengths.
#[test]
fn the_state_is_recorded_when_a_season_begins() {
    let mut sim: Sim<Orchard> = Sim::new(OrchardWorld::new("Orchard", "apples"), Pipeline::new());
    sim.run_ticks(20 * TICKS_PER_DAY).unwrap();
    let seasons: Vec<_> = sim
        .checkpoints()
        .iter()
        .map(|c| (c.period, c.tick / TICKS_PER_DAY))
        .collect();
    assert_eq!(seasons, [(1, 4), (2, 10), (3, 13), (4, 15), (5, 19)]);
    let log = ReplayLog::record(&sim).to_canon().to_canonical_string();
    assert!(
        log.contains(r#""season_hashes":["#) && !log.contains("day"),
        "{log}"
    );
    assert_eq!(Sky::at(4 * TICKS_PER_DAY - 1).season, 0);
}

/// The sample is a game, not only something that hashes: trees grow, bear fruit, and refuse nonsense.
#[test]
fn trees_grow_and_bear_fruit() {
    let mut sim: Sim<Orchard> = Sim::new(OrchardWorld::new("Orchard", "apples"), Pipeline::new());
    sim.submit(0, plant("apple")).unwrap();
    sim.submit(1, plant("")).unwrap();
    let mut kinds = std::collections::BTreeSet::new();
    for _ in 0..12 * TICKS_PER_DAY {
        kinds.extend(sim.step().unwrap().events.into_iter().map(|e| e.kind));
    }
    let trees = &sim.world().game.trees;
    assert_eq!(trees.len(), 1);
    assert!(trees.iter().all(|(_, t)| t.fruit > 0));
    let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
    assert_eq!(
        kinds,
        ["input_rejected", "rain.fell", "tree.bears", "tree.planted"]
    );
}
