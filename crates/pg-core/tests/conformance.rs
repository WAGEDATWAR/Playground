//! Playground passes the engine's conformance suite: once as the plain developer world, once as a town with the
//! shipped base pack.

use ob_conformance::{check, Subject, CHECKS};
use ob_content::{ComponentRegistry, DirPack, Limits};
use pg_core::canon::ToCanon;
use pg_core::content::{load_pack, ContentSet};
use pg_core::id::{EntityId, Kind};
use pg_core::input::{Command, KernelCommand, SettingChange, SimInput};
use pg_core::map::{MapData, Tile};
use pg_core::read::Reader;
use pg_core::time::TICKS_PER_DAY;
use pg_core::world::{Playground, WorldState};
use std::path::PathBuf;
use std::sync::Arc;

fn cmd(c: Command) -> SimInput {
    SimInput::Command {
        actor: None,
        cmd: c,
    }
}

fn base() -> Arc<ContentSet> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/base");
    let pack = load_pack(&DirPack::new(dir), &Limits::default()).unwrap();
    Arc::new(ContentSet::build(vec![pack], ComponentRegistry::builtin()).unwrap())
}

/// A map counts its edits (the count keys the path cache) and marks edited chunks for the renderer. Neither is
/// saved, so a loaded map starts over.
fn forget_map_edits(world: &mut WorldState) {
    let maps: Vec<EntityId> = world.game.maps.iter().map(|(id, _)| id).collect();
    for id in maps {
        if let Some(map) = world.game.maps.get_mut(id) {
            *map = MapData::from_reader(Reader::new(&map.to_canon(), "")).unwrap();
        }
    }
}

#[test]
fn the_developer_world_conforms() {
    let map = EntityId::new(Kind::Map, 1);
    let mut inputs = vec![(
        0,
        cmd(Command::DevCreateMap {
            w: 24,
            h: 24,
            style: 1,
        }),
    )];
    for name in ["Ann", "Bob", "Cy"] {
        let name = name.to_owned();
        inputs.push((
            0,
            cmd(Command::DevSpawnPawn {
                map,
                at: None,
                name,
            }),
        ));
    }
    inputs.push((
        900,
        cmd(Command::DevPropose {
            proposer: EntityId::new(Kind::Pawn, 1),
            invitee: EntityId::new(Kind::Pawn, 2),
            start: 30,
            len: 2,
            at: Tile::new(1, 0),
            expires_in: 3_000,
            reschedulable: false,
        }),
    ));
    inputs.push((
        1_000,
        SimInput::SettingChange(SettingChange::SlotMinutes(60)),
    ));
    inputs.push((
        1_200,
        SimInput::Kernel {
            actor: None,
            cmd: KernelCommand::QuarantinePack {
                pack: "slowpoke".into(),
                reason: "too slow".into(),
            },
        },
    ));
    let subject = Subject::<Playground> {
        seed: "conformance".into(),
        content: None,
        inputs,
        extra: (TICKS_PER_DAY + 40, cmd(Command::DevNudge { amount: 7 })),
        ticks: 2 * TICKS_PER_DAY + 500,
        untouched: &["households", "journal", "objects", "relationships", "town"],
        settle: forget_map_edits,
    };
    assert_eq!(check(&subject), Ok(CHECKS.len()));
}

#[test]
fn a_town_conforms() {
    let subject = Subject::<Playground> {
        seed: "conformance-town".into(),
        content: Some(base()),
        inputs: vec![(
            0,
            cmd(Command::GenerateTown {
                w: 64,
                h: 64,
                water: 5,
                residents: 6,
                tone: "cozy".into(),
            }),
        )],
        // Closing a tile is a change every later path has to respect.
        extra: (
            TICKS_PER_DAY + 40,
            cmd(Command::DevSetBlocked {
                map: EntityId::new(Kind::Map, 1),
                at: Tile::new(0, 0),
                blocked: true,
            }),
        ),
        ticks: 2 * TICKS_PER_DAY + 500,
        untouched: &["commitments", "objects", "probe"],
        settle: forget_map_edits,
    };
    assert_eq!(check(&subject), Ok(CHECKS.len()));
}
