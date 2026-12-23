use super::*;

#[test]
fn every_function_is_unique_and_well_formed() {
    let mut paths = function_paths();
    paths.sort();
    let n = paths.len();
    paths.dedup();
    assert_eq!(paths.len(), n, "duplicate function path");
    for f in FUNCTIONS {
        assert!(f.path().starts_with(&format!("{}.", f.namespace.root())));
        assert!(!f.summary.is_empty() && f.signature.starts_with('('));
        assert!(f.capability.is_none_or(|c| CAPABILITIES.contains(&c)));
    }
}

#[test]
fn hook_points_are_sane_and_resolve_with_clamping() {
    for h in HOOK_POINTS {
        assert!(h.min <= h.default && h.default <= h.max, "{}", h.id);
    }
    let h = hook_point("movement.speed_modifier").unwrap();
    assert_eq!(h.resolve(&[]), 1000);
    assert_eq!(h.resolve(&[1200]), 1200);
    assert_eq!(h.resolve(&[1200, 1200]), 1440, "permille factors multiply");
    assert_eq!(h.resolve(&[100]), 500, "clamped up");
    assert_eq!(h.resolve(&[9000, 9000]), 1500, "clamped down");
    assert!(hook_point("movement.speed_modifer").is_none());
}

#[test]
fn combiners_combine() {
    assert_eq!(Combiner::Sum.combine(&[1, 2, 3], 0), 6);
    assert_eq!(Combiner::Min.combine(&[4, 2, 9], 0), 2);
    assert_eq!(Combiner::Max.combine(&[4, 2, 9], 0), 9);
    assert_eq!(Combiner::FirstWins.combine(&[7, 8], 0), 7);
    assert_eq!(Combiner::ProductPermille.combine(&[500, 500], 1000), 250);
    assert_eq!(Combiner::Sum.combine(&[], 42), 42);
    assert_eq!(Combiner::Sum.combine(&[i64::MAX, 5], 0), i64::MAX);
    assert_eq!(
        Combiner::ProductPermille.combine(&[i64::MAX, i64::MAX], 1000),
        i64::MAX
    );
}

#[test]
fn capabilities_decide_what_is_allowed() {
    let none = allowed_functions([]);
    assert!(none.iter().all(|f| f.capability.is_none()));
    assert!(none.iter().any(|f| f.path() == "eng.rand"));
    let data = allowed_functions(["data"]);
    assert!(data.iter().any(|f| f.path() == "eng.components.register"));
    assert!(!data.iter().any(|f| f.path() == "eng.systems.register"));
}

#[test]
fn unknown_api_names_get_hints() {
    assert!(unknown_path_hint("pg.component.register").contains("pg.components.register"));
    assert!(unknown_path_hint("pg.hook.on").contains("pg.hooks.on"));
    assert!(unknown_path_hint("eng.hook.on").contains("eng.hooks.on"));
    assert_eq!(unknown_path_hint("pg.totally.unrelated.thing"), "");
}

#[test]
fn the_generated_definitions_and_docs_mention_everything() {
    let defs = render_luau_defs();
    let docs = render_docs();
    for f in FUNCTIONS {
        assert!(
            defs.contains(&format!("{}: {}", f.name, f.signature)),
            "{}",
            f.path()
        );
        assert!(docs.contains(&f.path()));
        if let Some(a) = f.alias() {
            assert!(docs.contains(&a), "{a}");
        }
    }
    for t in TYPES {
        assert!(defs.contains(&format!("export type {} =", t.name)));
    }
    for h in HOOK_POINTS {
        assert!(docs.contains(h.id));
    }
    assert!(defs.starts_with("--!strict"));
    assert!(defs.contains("declare pg: {"));
    assert!(defs.contains("declare eng: {"));
}

#[test]
fn api_0_2_adds_actions_events_and_the_commitment_hook() {
    assert_eq!(API_VERSION, (0, 2));
    let actions = find_function("actions", "register").unwrap();
    assert_eq!(actions.capability, Some("systems"));
    assert_eq!(actions.phase, Phase::Load);
    assert_eq!(actions.since, "0.2");
    let events = find_function("events", "on").unwrap();
    assert_eq!(events.capability, Some("data"));
    assert_eq!(events.phase, Phase::Load);
    let data = allowed_functions(["data"]);
    assert!(data.iter().any(|f| f.path() == "eng.events.on"));
    assert!(!data.iter().any(|f| f.path() == "pg.actions.register"));
    let h = hook_point("commitment.accept_modifier").unwrap();
    assert_eq!(h.combiner, Combiner::Sum);
    let pairs: Vec<&str> = HOOK_POINTS
        .iter()
        .filter(|p| p.pair)
        .map(|p| p.id)
        .collect();
    assert_eq!(pairs, [h.id], "the only question about a pair");
    for p in HOOK_POINTS {
        assert_eq!(p.pair, p.context.contains("other: Entity"), "{}", p.id);
    }
    assert_eq!(h.resolve(&[]), 0);
    assert_eq!(h.resolve(&[100, 50]), 150, "answers add up");
    assert_eq!(h.resolve(&[1_000, 1_000]), 300, "and are clamped");
    assert_eq!(h.resolve(&[-1_000]), -300);
    // Everything new is dated, so the compatibility report can say what a 0.1 pack does not know.
    for f in FUNCTIONS {
        assert!(f.since == "0.1" || f.since == "0.2", "{}", f.path());
    }
    assert!(render_luau_defs().contains("API 0.2"));
    assert!(render_docs().starts_with("# The scripting API 0.2"));
}

#[test]
fn engine_areas_are_eng_and_the_0_1_names_keep_working() {
    // Playground's own area stays `pg.*`; everything else is the engine's.
    for f in FUNCTIONS {
        let want = if f.module == "actions" {
            Namespace::Pg
        } else {
            Namespace::Eng
        };
        assert_eq!(f.namespace, want, "{}", f.path());
    }
    // Every 0.1 function keeps its old `pg.*` name; new 0.2 engine functions have none.
    let rand = find_path("pg.rand").unwrap();
    assert_eq!(rand.path(), "eng.rand");
    assert_eq!(find_path("eng.rand").unwrap().path(), "eng.rand");
    assert_eq!(
        find_path("pg.components.register").unwrap().path(),
        "eng.components.register"
    );
    assert!(find_path("pg.events.on").is_none(), "new in 0.2: eng only");
    assert_eq!(find_path("eng.events.on").unwrap().alias(), None);
    assert!(find_path("eng.actions.register").is_none());
    assert_eq!(find_path("pg.actions.register").unwrap().alias(), None);
    for f in FUNCTIONS.iter().filter(|f| f.since == "0.1") {
        assert!(f.alias().is_some(), "{}", f.path());
    }
    let paths = function_paths();
    let mut unique = paths.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), paths.len(), "no path names two functions");
}
