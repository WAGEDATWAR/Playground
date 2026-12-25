//! Playground's content: the engine's pack loader (`ob-content`) carrying Playground's own tables
//! ([`GameData`]). Everything that needs a whole content set uses these names; ids, schemas, reports and
//! the other parts that no game table touches come from `ob-content` directly.

use crate::gamedata::GameData;
use ob_content::{Limits, PackFiles, ValidationReport};

pub type ContentSet = ob_content::ContentSet<GameData>;
pub type LoadedPack = ob_content::LoadedPack<GameData>;

/// Loads and validates a pack, Playground's tables included. On any error the whole report is returned.
pub fn load_pack(source: &dyn PackFiles, limits: &Limits) -> Result<LoadedPack, ValidationReport> {
    ob_content::load_pack(source, limits)
}
