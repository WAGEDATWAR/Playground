//! The engine's own tool, run as a program: everything here works without another game in the tree.

use std::path::PathBuf;
use std::process::Command;

/// Runs `ob` and returns whether it succeeded and what it printed.
fn ob(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ob"))
        .args(args)
        .output()
        .unwrap();
    let text = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8(text).unwrap())
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ob-cli-{}-{name}", std::process::id()))
}

#[test]
fn the_help_speaks_of_ob_and_lists_the_command_orchard_plugs_in() {
    let (ok, text) = ob(&["help"]);
    assert!(
        ok && text.starts_with("ob - Oberon developer tool"),
        "{text}"
    );
    for command in [
        "ob selftest",
        "ob replay --bisect",
        "ob content lint",
        "ob grow",
    ] {
        assert!(
            text.contains(&format!("\n    {command}")),
            "{command} is missing:\n{text}"
        );
    }
    assert!(!text.contains("{tool}"), "{text}");
}

#[test]
fn an_orchard_log_replays_and_a_different_one_is_told_apart() {
    let paths = [temp("a.orlog"), temp("b.json")];
    let [a, b] = [0, 1].map(|i| paths[i].to_str().unwrap());
    assert!(ob(&["grow", "--seed", "one", "--log", a]).0);
    assert!(ob(&["grow", "--seed", "two", "--log", b]).0);

    let (ok, text) = ob(&["replay", a, "--snapshot-at", "333"]);
    assert!(ok && text.contains("REPLAY OK"), "{text}");
    assert!(text.contains("  season   1  "), "{text}");

    let (ok, text) = ob(&["replay", "--bisect", a, b]);
    assert!(
        !ok && text.contains("first difference while processing tick"),
        "{text}"
    );
    for path in &paths {
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn the_games_streams_kinds_and_events_are_known() {
    assert!(ob(&["selftest"]).0);
    assert!(ob(&["id", "tree", "46"]).1.contains("tree_1a"));
    assert!(ob(&["events", "show", "tree.bears"])
        .1
        .contains("first fruit"));
    assert!(!ob(&["id", "pawn", "46"]).0);
}
