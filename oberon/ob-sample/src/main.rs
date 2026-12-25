//! Runs the sample game for a few days and prints what happened: `cargo run -p ob-sample -- [seed]`.

use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::replay::{replay, ReplayLog};
use ob_kernel::sim::Sim;
use ob_sample::{Command, Orchard, OrchardWorld, TICKS_PER_DAY};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let seed = std::env::args().nth(1).unwrap_or_else(|| "apples".into());
    let mut sim: Sim<Orchard> = Sim::new(OrchardWorld::new("Orchard", seed), Pipeline::new());
    for (tick, sort) in [(0, "apple"), (90, "pear")] {
        let cmd = Command::Plant { sort: sort.into() };
        sim.submit(tick, SimInput::Command { actor: None, cmd })?;
    }
    for _ in 0..12 * TICKS_PER_DAY {
        for e in sim.step()?.events {
            println!(
                "tick {:4}  {} {}",
                e.tick,
                e.kind,
                e.detail.to_canonical_string()
            );
        }
    }
    for (id, t) in sim.world().game.trees.iter() {
        println!("{id}: {}, height {}, fruit {}", t.sort, t.height, t.fruit);
    }
    println!("state {}", sim.world().state_hash().to_hex());
    let again = replay(&ReplayLog::record(&sim), None)?;
    println!(
        "replayed from its log: {}",
        if again.ok() { "the same" } else { "DIFFERENT" }
    );
    Ok(())
}
