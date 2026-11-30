//! Errors that stop a conversion, and reasons a single map is not imported.

use std::io;
use std::path::PathBuf;

use steel_utils::MC_VERSION;
use steel_utils::version::DATA_VERSION;
use thiserror::Error;

/// A problem that stops the whole conversion before any map is written.
#[derive(Debug, Error)]
pub enum ConvertError {
    /// A world path is not a directory.
    #[error("{} is not a directory", .0.display())]
    NotADirectory(PathBuf),
    /// The Steel path is not a world Steel has created.
    #[error(
        "{} has no level.toml, so it is not a Steel world folder; point at the domain \
         default world's folder and start the server once if it was never created",
        .0.display()
    )]
    NotASteelWorld(PathBuf),
    /// The vanilla world has no map files in either layout.
    #[error(
        "found no vanilla maps in {path}/data/minecraft/maps or {path}/data",
        path = .0.display()
    )]
    NoVanillaMaps(PathBuf),
    /// The vanilla world has map files in both layouts.
    #[error(
        "{} has maps in both data/minecraft/maps and the legacy data/map_<id>.dat layout; \
         vanilla's own upgrade refuses such a world, so remove the stale set first",
        .0.display()
    )]
    BothLayouts(PathBuf),
    /// Reading a folder failed.
    #[error("could not read {}: {}", .0.display(), .1)]
    Io(PathBuf, #[source] io::Error),
    /// Steel's id counter could not be read or written.
    #[error("Steel's map id counter failed: {0}")]
    SteelIndex(#[source] io::Error),
}

/// Why one vanilla map was not imported.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MapFailure {
    /// The file could not be read as vanilla saved data.
    #[error("{0}")]
    InvalidFile(String),
    /// The map was saved by a newer Minecraft than Steel targets.
    #[error("saved with data version {0}, newer than Minecraft {MC_VERSION}'s {DATA_VERSION}")]
    NewerDataVersion(i32),
    /// Vanilla 26.3 itself would not load this map.
    #[error("vanilla would not load it: {0}")]
    RejectedByVanilla(String),
    /// Vanilla would load this map, but Steel cannot convert it exactly.
    #[error("not supported: {0}")]
    Unsupported(String),
    /// Reading the vanilla file or writing the Steel file failed.
    #[error("I/O error: {0}")]
    Io(String),
}
