//! The seam between the pack loader and a game's own data tables (Oberon seam S8, ED-019).
//!
//! The engine knows that a pack may carry JSON files under [`GAME_DIR`]; what they mean belongs to the game.
//! A game implements [`GameTables`] once, and [`load_pack`](crate::load_pack) and
//! [`ContentSet`](crate::ContentSet) then carry its tables through loading, merging and checking:
//!
//! 1. [`GameTables::parse`] reads one pack's files when the pack loads;
//! 2. [`GameTables::merge`] folds the packs together in load order, starting from the default;
//! 3. [`GameTables::check`] looks at the merged whole, together with the merged strings.
//!
//! The type is static (a type parameter), so reading a table costs nothing over a plain field. The default
//! parameter `()` is a game with no tables.

use crate::report::ValidationReport;
use crate::strings::Strings;
use ob_canon::Canon;
use std::collections::BTreeMap;
use std::fmt::Debug;

/// Where a pack keeps its game tables.
pub const GAME_DIR: &str = "data/game/";

/// A game's own content tables.
pub trait GameTables: Clone + Debug + Default + PartialEq + Eq + Send + Sync + 'static {
    /// Reads one pack's files under [`GAME_DIR`] (pack path to parsed JSON). Problems go in the report; an
    /// error there fails the pack.
    fn parse(files: &BTreeMap<String, Canon>, report: &mut ValidationReport) -> Self;

    /// Adds the tables of `pack`, which loads after everything already merged.
    fn merge(&mut self, other: Self, pack: &str, report: &mut ValidationReport);

    /// Checks the merged tables. An error fails the content set.
    fn check(&self, strings: &Strings, report: &mut ValidationReport);
}

/// A game with no tables: any file under [`GAME_DIR`] is reported as unknown.
impl GameTables for () {
    fn parse(files: &BTreeMap<String, Canon>, report: &mut ValidationReport) {
        for path in files.keys() {
            report.warn(
                "unknown_game_file",
                path.clone(),
                "this game has no data tables, so the file is not read",
            );
        }
    }

    fn merge(&mut self, _other: (), _pack: &str, _report: &mut ValidationReport) {}

    fn check(&self, _strings: &Strings, _report: &mut ValidationReport) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{load_pack, ComponentRegistry, ContentSet, Limits, LoadedPack, MemoryPack};

    /// A toy game: one table of named numbers, later packs win, and every name needs a string.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct Prices(BTreeMap<String, i64>, Vec<String>);

    impl GameTables for Prices {
        fn parse(files: &BTreeMap<String, Canon>, report: &mut ValidationReport) -> Prices {
            let mut out = Prices::default();
            for (path, value) in files {
                match value {
                    Canon::Map(m) => {
                        for (k, v) in m {
                            out.0.insert(k.clone(), v.as_i64().unwrap_or(0));
                        }
                    }
                    _ => report.error("bad_type", path.clone(), "expected an object"),
                }
            }
            out
        }

        fn merge(&mut self, other: Prices, pack: &str, _report: &mut ValidationReport) {
            self.0.extend(other.0);
            self.1.push(pack.to_owned());
        }

        fn check(&self, strings: &Strings, report: &mut ValidationReport) {
            for (k, v) in &self.0 {
                if *v < 0 {
                    report.error("negative_price", k.clone(), "a price is at least 0");
                }
                if strings.get("en", &format!("price.{k}")).is_none() {
                    report.warn("missing_string", k.clone(), "no name");
                }
            }
        }
    }

    fn files(id: &str, depends: &str, prices: &str) -> MemoryPack {
        MemoryPack::new()
            .with(
                "pack.json",
                &format!(r#"{{"id":"{id}","name":"{id}","version":"1","depends":{depends}}}"#),
            )
            .with("data/game/prices.json", prices)
    }

    fn pack(id: &str, depends: &str, prices: &str) -> LoadedPack<Prices> {
        load_pack(&files(id, depends, prices), &Limits::default()).unwrap_or_else(|r| panic!("{r}"))
    }

    fn build(packs: Vec<LoadedPack<Prices>>) -> Result<ContentSet<Prices>, ValidationReport> {
        ContentSet::build(packs, ComponentRegistry::builtin())
    }

    #[test]
    fn tables_are_parsed_merged_in_load_order_and_checked() {
        let shop = pack("a_shop", r#"[{"id":"base"}]"#, r#"{"tea":3}"#);
        let base = pack("base", "[]", r#"{"tea":2,"bun":5}"#);
        let set = build(vec![shop, base]).unwrap();
        assert_eq!(set.game().1, ["base", "a_shop"]);
        assert_eq!(set.game().0.get("tea"), Some(&3), "the later pack wins");
        assert_eq!(set.game().0.get("bun"), Some(&5));
        assert!(set.warnings().has_code("missing_string"));
    }

    #[test]
    fn an_error_from_parse_fails_the_pack_and_from_check_fails_the_set() {
        let bad = load_pack::<Prices>(&files("base", "[]", "[1]"), &Limits::default());
        assert!(bad.unwrap_err().has_code("bad_type"));
        let set = build(vec![pack("base", "[]", r#"{"tea":-1}"#)]);
        assert!(set.unwrap_err().has_code("negative_price"));
    }

    #[test]
    fn the_pack_hash_does_not_depend_on_the_games_types() {
        let f = files("base", "[]", r#"{"tea":2}"#);
        let with = load_pack::<Prices>(&f, &Limits::default()).unwrap();
        let without = load_pack::<()>(&f, &Limits::default()).unwrap();
        assert_eq!(with.hash, without.hash);
        assert!(without.warnings.has_code("unknown_game_file"));
    }
}
