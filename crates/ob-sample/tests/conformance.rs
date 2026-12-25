//! The sample game passes the conformance suite, using only `ob-*` crates.

use ob_conformance::{check, Subject, CHECKS};
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::sim::Sim;
use ob_sample::{Command, Orchard, OrchardWorld, TICKS_PER_DAY};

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
        extra: (3 * TICKS_PER_DAY + 7, plant("quince")),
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
