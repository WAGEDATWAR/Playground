//! What Playground's files are called and hold. Everything a released version may have written is pinned here; how
//! slots, exports and logs behave is tested in `ob-persist`.

use crate::codec::{decode, Container};
use crate::logfile::{encode_log, read_any, Bundle};
use crate::store::{LoadOptions, SlotStore};
use crate::testkit::town_sim;
use crate::{PlaygroundSaves, Saves};
use ob_host::MemStorage;
use pg_core::replay::ReplayLog;
use pg_core::sim::Sim;

/// Four pawns in a small town, a day and a half old.
fn town() -> Sim {
    let mut sim = town_sim();
    sim.run_ticks(21_600).unwrap();
    sim
}

#[test]
fn the_names_of_playgrounds_files_never_change() {
    let names = PlaygroundSaves::NAMES;
    let files: Vec<_> = Container::ALL
        .into_iter()
        .map(|c| (names.file(c).magic, names.file(c).extension))
        .collect();
    assert_eq!(
        files,
        [
            (*b"PGSAVE\0\x01", "pgsave"),
            (*b"PGRLOG\0\x01", "pglog"),
            (*b"PGBNDL\0\x01", "pgbundle"),
        ]
    );
    assert_eq!(
        [
            names.manifest_format,
            names.export_format,
            names.bundle_format
        ],
        [
            "playground-world",
            "playground-export",
            "playground-bugbundle"
        ]
    );
    assert_eq!(
        decode(names.save, b"no", 10).unwrap_err().to_string(),
        "not a Playground save file"
    );
}

#[test]
fn a_saved_town_has_the_files_and_the_manifest_it_always_had() {
    let mem = MemStorage::new();
    let store = SlotStore::new(&mem);
    let world = town().world().clone();
    store
        .save_with("town", &world, &[], "t", Some(b"png"))
        .unwrap();
    assert_eq!(
        mem.names(),
        [
            "worlds/town/manifest.json",
            "worlds/town/state.1.pgsave",
            "worlds/town/thumb.1.png"
        ]
    );
    let manifest = String::from_utf8(mem.get_raw("worlds/town/manifest.json").unwrap()).unwrap();
    let hash = world.state_hash().to_hex();
    assert_eq!(
        manifest,
        format!(
            r#"{{"content_refs":[],"format":"playground-world","generations":[{{"day":1,"generation":1,"play_ticks":21600,"saved_iso":"t","state_hash":"{hash}"}}],"name":"Kit Town","schema":4,"seed_text":"kit-seed","summary":{{"maps":1,"objects":0,"population":4,"thumbnail":"worlds/town/thumb.1.png"}}}}"#
        )
    );
    let back = store.load("town", &LoadOptions::default()).unwrap();
    assert_eq!(back.world.state_hash(), world.state_hash());
}

#[test]
fn logs_and_bundles_of_a_town_replay() {
    let log = ReplayLog::record(&town());
    assert_eq!(read_any(&encode_log(&log)).unwrap(), log);
    let bundle = Bundle::make(&log, 10_000, None, "stuck at noon", "t", "v").unwrap();
    let tail = read_any(&bundle.encode()).unwrap();
    assert!(pg_core::replay::replay(&tail, None).unwrap().ok());
    assert_eq!(tail.final_hash, log.final_hash);
}
