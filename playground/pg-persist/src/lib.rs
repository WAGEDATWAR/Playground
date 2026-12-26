//! Playground's side of persistence (`ob-persist`): what its files are called, the schemas it can still read, and
//! the scenario runner. Blueprint §13, §20.
//!
//! [`PlaygroundSaves`] tells the engine about this game; the aliases below save everyone else from having to
//! name it.
#![forbid(unsafe_code)]

mod migrations;
pub mod plan_watch;
pub mod scenario;

pub use ob_persist::{archive, codec, compat, crash, Names, Saves};

use codec::FileKind;
use ob_content::ValidationReport;
use ob_persist::migrate::Migrations;
use pg_game::containment::validate_containment;
use pg_game::content::ContentSet;
use pg_game::world::{Playground, WorldState, SCHEMA_VERSION};

/// Playground, as the persistence layer sees it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PlaygroundSaves;

const PRODUCT: &str = "Playground";

const fn file(magic: [u8; 8], extension: &'static str) -> FileKind {
    FileKind {
        product: PRODUCT,
        magic,
        extension,
    }
}

impl Saves for PlaygroundSaves {
    type Game = Playground;

    const NAMES: Names = Names {
        product: PRODUCT,
        save: file(*b"PGSAVE\0\x01", "pgsave"),
        log: file(*b"PGRLOG\0\x01", "pglog"),
        bundle: file(*b"PGBNDL\0\x01", "pgbundle"),
        manifest_format: "playground-world",
        export_format: "playground-export",
        bundle_format: "playground-bugbundle",
    };

    const COUNTS: &'static [&'static str] = &["population", "maps", "objects"];

    fn counts(world: &WorldState) -> Vec<u32> {
        let game = &world.game;
        [game.pawns.len(), game.maps.len(), game.objects.len()]
            .into_iter()
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
            .collect()
    }

    fn migrations() -> Migrations {
        // The steps are contiguous (a test builds the chain). If they ever were not, nothing but the current
        // schema would load.
        Migrations::new(PRODUCT, SCHEMA_VERSION, migrations::steps())
            .unwrap_or_else(|_| Migrations::none(PRODUCT, SCHEMA_VERSION))
    }

    fn validate(world: &WorldState, content: &ContentSet) -> ValidationReport {
        validate_containment(world, content)
    }
}

/// World slots ([`ob_persist::store`]).
pub mod store {
    use crate::PlaygroundSaves;
    pub use ob_persist::store::{
        valid_world_id, GenerationInfo, LoadError, Manifest, Recovery, SaveError, SaveReport,
        WorldSummary,
    };

    pub type SlotStore<'a> = ob_persist::store::SlotStore<'a, PlaygroundSaves>;
    pub type LoadOptions<'a> = ob_persist::store::LoadOptions<'a, PlaygroundSaves>;
}

/// World export and import ([`ob_persist::export`]).
pub mod export {
    use crate::compat::ContentRefRecord;
    use crate::PlaygroundSaves;
    pub use ob_persist::export::{commit_import, import_world, ImportError};
    use pg_game::world::WorldState;

    pub type ImportOptions<'a> = ob_persist::export::ImportOptions<'a, PlaygroundSaves>;

    /// Builds an export of `world` as canonical JSON bytes.
    pub fn export_world(
        world: &WorldState,
        content_refs: &[ContentRefRecord],
        app_version: &str,
        created_iso: &str,
    ) -> Vec<u8> {
        ob_persist::export::export_world::<PlaygroundSaves>(
            world,
            content_refs,
            app_version,
            created_iso,
        )
    }
}

/// Compressed replay logs and bug bundles ([`ob_persist::logfile`]).
pub mod logfile {
    use crate::PlaygroundSaves;
    pub use ob_persist::logfile::LogFileError;
    use pg_game::replay::ReplayLog;

    pub type Bundle = ob_persist::logfile::Bundle<PlaygroundSaves>;

    pub fn encode_log(log: &ReplayLog) -> Vec<u8> {
        ob_persist::logfile::encode_log::<PlaygroundSaves>(log)
    }

    pub fn read_any(bytes: &[u8]) -> Result<ReplayLog, LogFileError> {
        ob_persist::logfile::read_any::<PlaygroundSaves>(bytes)
    }
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
