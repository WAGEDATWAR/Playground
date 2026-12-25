//! Persistence: the save container, slot manager, migrations, export and import, archive safety, compressed
//! replay logs, bug bundles and crash reports. Blueprint §13, §20.
//!
//! Everything here works for any game on the kernel. What a game's files are called, which older schemas it can
//! still read and what makes a loaded world valid come from its [`Saves`].
#![forbid(unsafe_code)]

pub mod archive;
pub mod codec;
pub mod compat;
pub mod crash;
pub mod export;
pub mod logfile;
pub mod migrate;
pub mod saves;
pub mod store;

pub use saves::{Names, Saves};

#[cfg(test)]
mod testkit;
