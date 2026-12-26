//! Shared fixtures for this crate's tests: `ob-sample`'s Orchard, with files of its own.

use crate::codec::FileKind;
use crate::compat::ContentRefRecord;
use crate::migrate::Migrations;
use crate::{Names, Saves};
use ob_kernel::input::SimInput;
use ob_kernel::pipeline::Pipeline;
use ob_kernel::sim::Sim;
use ob_sample::{Command, Orchard, OrchardWorld};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OrchardSaves;

const fn file(magic: [u8; 8], extension: &'static str) -> FileKind {
    FileKind {
        product: "Orchard",
        magic,
        extension,
    }
}

impl Saves for OrchardSaves {
    type Game = Orchard;
    const NAMES: Names = Names {
        product: "Orchard",
        save: file(*b"ORSAVE\0\x01", "orsave"),
        log: file(*b"ORRLOG\0\x01", "orlog"),
        bundle: file(*b"ORBNDL\0\x01", "orbundle"),
        manifest_format: "orchard-world",
        export_format: "orchard-export",
        bundle_format: "orchard-bugbundle",
    };
    const COUNTS: &'static [&'static str] = &["trees", "fruit"];

    fn counts(world: &OrchardWorld) -> Vec<u32> {
        let trees = &world.game.trees;
        let fruit: i64 = trees.iter().map(|(_, t)| t.fruit).sum();
        vec![trees.len() as u32, fruit as u32]
    }

    fn migrations() -> Migrations {
        Migrations::none("Orchard", 1)
    }
}

/// An orchard of eight trees, not yet run.
pub fn orchard() -> Sim<Orchard> {
    let mut sim = Sim::new(
        OrchardWorld::new("Slot Orchard", "slot-seed"),
        Pipeline::new(),
    );
    for i in 0..8 {
        let cmd = Command::Plant {
            sort: format!("s{i}"),
        };
        sim.submit(0, SimInput::Command { actor: None, cmd })
            .unwrap();
    }
    sim
}

pub fn world_at(ticks: u64) -> OrchardWorld {
    let mut sim = orchard();
    sim.run_ticks(ticks).unwrap();
    sim.world().clone()
}

pub fn refs() -> Vec<ContentRefRecord> {
    vec![ContentRefRecord {
        pack_id: "base".into(),
        version: "0.1.0".into(),
        hash: "abcdef0123456789".into(),
    }]
}
