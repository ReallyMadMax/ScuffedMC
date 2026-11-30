//! What a conversion did, map by map.

use std::fmt;
use std::path::PathBuf;

use crate::error::MapFailure;
use crate::vanilla_world::VanillaLayout;

/// The outcome of one conversion run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionReport {
    /// Whether this run only previewed the import.
    pub dry_run: bool,
    /// The vanilla layout the maps came from.
    pub layout: VanillaLayout,
    /// The vanilla folder holding the maps.
    pub vanilla_folder: PathBuf,
    /// The Steel world the maps went to.
    pub steel_world: PathBuf,
    /// Maps written to Steel, in id order.
    pub imported: Vec<ImportedMap>,
    /// Maps left alone because Steel already has a map with that id.
    pub skipped: Vec<SkippedMap>,
    /// Maps that could not be imported.
    pub failed: Vec<FailedMap>,
    /// Problems that did not stop any map, such as an unreadable vanilla id counter.
    pub warnings: Vec<String>,
    /// Steel's id counter before the run.
    pub previous_last_id: i32,
    /// Steel's id counter after the run, or what it would be after a dry run.
    pub last_id: i32,
}

/// A map that was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMap {
    /// The map id, unchanged from vanilla.
    pub id: i32,
    /// What vanilla's lenient load dropped or replaced on the way.
    pub notes: Vec<String>,
}

/// A map Steel already has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedMap {
    /// The map id.
    pub id: i32,
    /// Set when Steel's existing file could not be read; it is still never overwritten.
    pub unreadable: Option<String>,
}

/// A map that failed to import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedMap {
    /// The map id.
    pub id: i32,
    /// Why it failed.
    pub reason: MapFailure,
}

impl ConversionReport {
    /// Whether any map failed, which makes the command exit unsuccessfully.
    #[must_use]
    pub const fn has_failures(&self) -> bool {
        !self.failed.is_empty()
    }
}

impl fmt::Display for ConversionReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.dry_run {
            writeln!(formatter, "Dry run: nothing was written.")?;
        }
        writeln!(
            formatter,
            "Vanilla maps: {} ({})",
            self.vanilla_folder.display(),
            self.layout
        )?;
        writeln!(formatter, "Steel world:  {}", self.steel_world.display())?;

        let verb = if self.dry_run {
            "Would import"
        } else {
            "Imported"
        };
        writeln!(
            formatter,
            "{verb} {}: {}",
            count(self.imported.len()),
            ids(self.imported.iter().map(|map| map.id))
        )?;
        for map in &self.imported {
            for note in &map.notes {
                writeln!(formatter, "  map {}: {note}", map.id)?;
            }
        }

        writeln!(
            formatter,
            "Skipped {} that already exist in Steel: {}",
            count(self.skipped.len()),
            ids(self.skipped.iter().map(|map| map.id))
        )?;
        for map in &self.skipped {
            if let Some(error) = &map.unreadable {
                writeln!(
                    formatter,
                    "  map {}: existing Steel file is unreadable ({error})",
                    map.id
                )?;
            }
        }

        writeln!(formatter, "Failed {}:", count(self.failed.len()))?;
        for map in &self.failed {
            writeln!(formatter, "  map {}: {}", map.id, map.reason)?;
        }

        for warning in &self.warnings {
            writeln!(formatter, "Warning: {warning}")?;
        }
        let tense = if self.dry_run { "would be" } else { "is now" };
        write!(
            formatter,
            "Steel last_id {tense} {} (was {})",
            self.last_id, self.previous_last_id
        )
    }
}

fn count(maps: usize) -> String {
    if maps == 1 {
        "1 map".to_owned()
    } else {
        format!("{maps} maps")
    }
}

fn ids(ids: impl Iterator<Item = i32>) -> String {
    let ids = ids.map(|id| id.to_string()).collect::<Vec<_>>();
    if ids.is_empty() {
        "none".to_owned()
    } else {
        ids.join(", ")
    }
}
