//! Playground's side of the vocabulary between the app shell and the screens ([`ob_ui_model::types`]): the saved
//! worlds, the in-game bar and the settings of a new town.

pub use ob_ui_model::types::{
    AiState, Auth, CapRow, Key, ModsView, PackAbout, PackRow, ProviderInfo, SettingItem,
    SettingKind, SettingValue, Text,
};
use std::fmt;

/// An event for Playground's screens.
pub type UiEvent = ob_ui_model::types::UiEvent<TownEvent>;
/// What Playground's screens ask the app to do.
pub type AppEffect = ob_ui_model::types::AppEffect<TownEffect>;

/// Toggles the town journal.
pub const JOURNAL_KEY: Key = Key::Char('j');

/// One saved world as the Saved Worlds list shows it (suggestion S-024), built from the manifest alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldEntry {
    pub id: String,
    pub name: String,
    pub day: u64,
    pub population: u32,
    pub play_ticks: u64,
    /// Time of the last save, as text.
    pub saved: String,
    pub packs: Vec<String>,
    /// Name of the thumbnail blob, if one was saved.
    pub thumbnail: Option<String>,
    /// The slot is marked damaged (a load fell back or failed).
    pub damaged: bool,
}

/// What the in-game bar shows. The app builds it from the latest render snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HudInfo {
    pub world_name: String,
    pub tick: u64,
    pub day: u64,
    pub minute_of_day: u32,
    pub running: bool,
    /// The world paused itself when the window lost focus and waits for the player.
    pub suspended: bool,
    /// `1x`, `3x`, `9x` or `27x`.
    pub speed: String,
    pub pawns: u32,
    /// A short status such as "Saved" or "Autosaving"; empty for none.
    pub status: String,
}

/// What the Boot screen learned.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BootInfo {
    pub worlds: Vec<WorldEntry>,
    pub settings: Vec<SettingItem>,
    pub ai: AiState,
    /// A bug bundle written by a crash last time, if any (suggestion S-028).
    pub crash_bundle: Option<String>,
    /// Problems found in the settings file; shown once.
    pub settings_warnings: Vec<String>,
}

/// The map sizes the New World screen offers.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapSize {
    Small,
    Medium,
    Large,
}

impl MapSize {
    pub const ALL: [MapSize; 3] = [MapSize::Small, MapSize::Medium, MapSize::Large];

    pub const fn id(self) -> &'static str {
        match self {
            MapSize::Small => "small",
            MapSize::Medium => "medium",
            MapSize::Large => "large",
        }
    }

    pub fn from_id(id: &str) -> Option<MapSize> {
        MapSize::ALL.into_iter().find(|m| m.id() == id)
    }

    pub const fn tiles(self) -> (i32, i32) {
        match self {
            MapSize::Small => (48, 36),
            MapSize::Medium => (64, 48),
            MapSize::Large => (96, 72),
        }
    }
}

/// The events only Playground has.
#[derive(Clone, PartialEq, Eq)]
pub enum TownEvent {
    Booted(Box<BootInfo>),
    WorldsListed(Vec<WorldEntry>),
    Hud(HudInfo),
}

impl fmt::Debug for TownEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TownEvent::Booted(_) => write!(f, "Booted"),
            TownEvent::WorldsListed(w) => write!(f, "WorldsListed({})", w.len()),
            TownEvent::Hud(h) => write!(f, "Hud(tick {})", h.tick),
        }
    }
}

/// The effects only Playground has.
#[derive(Clone, PartialEq, Eq)]
pub enum TownEffect {
    CreateWorld {
        name: String,
        seed: String,
        size: MapSize,
        residents: u32,
        /// Percent of the map that is water.
        water: u32,
        /// `cozy`, `standard` or `mature`.
        tone: String,
    },
    /// Generate a sample town for these settings in the background (the New world preview).
    PreviewWorld {
        seed: String,
        size: MapSize,
        residents: u32,
        water: u32,
        tone: String,
    },
}

impl fmt::Debug for TownEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TownEffect::CreateWorld {
                name,
                seed,
                size,
                residents,
                water,
                tone,
            } => write!(
                f,
                "CreateWorld({name}, {seed}, {size:?}, {residents}, water {water}, {tone})"
            ),
            TownEffect::PreviewWorld {
                seed,
                size,
                residents,
                water,
                tone,
            } => write!(
                f,
                "PreviewWorld({seed}, {size:?}, {residents}, water {water}, {tone})"
            ),
        }
    }
}
