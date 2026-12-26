//! Shared fixtures for this crate's tests.

use pg_game::commands::Command;
use pg_game::id::{EntityId, Kind};
use pg_game::input::SimInput;
use pg_game::sim::{Sim, TownSim};
use pg_game::world::WorldState;

pub fn cmd(c: Command) -> SimInput {
    SimInput::Command {
        actor: None,
        cmd: c,
    }
}

/// A sim with a small generated town and four pawns, not yet run.
pub fn town_sim() -> Sim {
    let mut sim = Sim::with_dev_systems(WorldState::new("Kit Town", "kit-seed"));
    sim.submit(
        0,
        cmd(Command::DevCreateMap {
            w: 24,
            h: 18,
            style: 1,
        }),
    )
    .unwrap();
    let map = EntityId::new(Kind::Map, 1);
    for i in 0..4 {
        sim.submit(
            0,
            cmd(Command::DevSpawnPawn {
                map,
                at: None,
                name: format!("P{i}"),
            }),
        )
        .unwrap();
    }
    sim
}
