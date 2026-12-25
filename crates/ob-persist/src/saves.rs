//! What a game tells the persistence layer about its files.

use crate::codec::{Container, FileKind};
use crate::migrate::Migrations;
use ob_content::ValidationReport;
use ob_kernel::game::Game;
use ob_kernel::world::World;
use std::fmt;

/// The names a game's files carry. Every one is part of a format: once a version is released they never change.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Names {
    /// The game's name in messages and crash reports.
    pub product: &'static str,
    /// One generation of a world.
    pub save: FileKind,
    /// A compressed replay log.
    pub log: FileKind,
    /// A bug bundle.
    pub bundle: FileKind,
    /// The `format` of a world's manifest.
    pub manifest_format: &'static str,
    /// The `format` of an exported world.
    pub export_format: &'static str,
    /// The `format` inside a bug bundle.
    pub bundle_format: &'static str,
}

impl Names {
    pub const fn file(&self, container: Container) -> FileKind {
        match container {
            Container::Save => self.save,
            Container::ReplayLog => self.log,
            Container::Bundle => self.bundle,
        }
    }

    /// Which container `bytes` start as, judged by the magic alone.
    pub fn detect(&self, bytes: &[u8]) -> Option<Container> {
        let head = bytes.get(..8)?;
        Container::ALL
            .into_iter()
            .find(|c| self.file(*c).magic == head)
    }
}

/// One game's saves. Implemented on a small marker type, so the crate the game's rules live in needs to know
/// nothing about files.
pub trait Saves: Copy + fmt::Debug + PartialEq + Eq + Send + Sync + 'static {
    type Game: Game;

    const NAMES: Names;

    /// What a manifest counts for the list of saved worlds, by the name it is stored under. A save written before
    /// a name was added no longer matches, so adding one needs the same care as a schema change.
    const COUNTS: &'static [&'static str];

    /// How many of each of [`Saves::COUNTS`] `world` has, in that order.
    fn counts(world: &World<Self::Game>) -> Vec<u32>;

    /// The older schemas this build can still read, and how. It ends at the game's current schema.
    fn migrations() -> Migrations;

    /// Checks a decoded world against the installed content. An error refuses the save.
    fn validate(
        _world: &World<Self::Game>,
        _content: &<Self::Game as Game>::Content,
    ) -> ValidationReport {
        ValidationReport::new()
    }
}
