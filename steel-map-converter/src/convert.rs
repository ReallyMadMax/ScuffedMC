//! Importing a vanilla world's maps into a Steel domain.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use steel_core::map::storage::{MapFiles, MapIndex};
use steel_registry::data_components::components::MapId;
use steel_utils::Identifier;
use steel_utils::version::DATA_VERSION;
use tokio::fs;

use crate::codec::{DecodedMap, decode_map_data, decode_map_index};
use crate::datafix::{FixError, fix_map_data, fix_map_index};
use crate::error::{ConvertError, MapFailure};
use crate::nbt_file::{data_version, read_saved_data};
use crate::report::{ConversionReport, FailedMap, ImportedMap, SkippedMap};
use crate::vanilla_world::VanillaMaps;

/// File every Steel world with persistent level data has.
const STEEL_LEVEL_FILE: &str = "level.toml";

/// What to import, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertOptions {
    /// The vanilla world folder, the one holding `level.dat`.
    pub vanilla_world: PathBuf,
    /// The Steel domain default world's folder, such as `saves/minecraft/worlds/overworld`.
    pub steel_world: PathBuf,
    /// Report what would happen without writing anything.
    pub dry_run: bool,
    /// Steel world keys to use instead of vanilla dimension ids.
    pub dimension_remap: DimensionRemap,
}

/// Vanilla dimension ids mapped to Steel world keys; unmapped ids are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DimensionRemap {
    keys: BTreeMap<String, String>,
}

impl DimensionRemap {
    /// Parses `VANILLA=STEEL` pairs of identifiers, such as
    /// `minecraft:overworld=survival:overworld`.
    pub fn parse<'a>(pairs: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let mut remap = Self::default();
        for pair in pairs {
            let Some((vanilla, steel)) = pair.split_once('=') else {
                return Err(format!("{pair:?} is not VANILLA=STEEL"));
            };
            let identifier = |key: &str| {
                key.parse::<Identifier>()
                    .map(|identifier| identifier.to_string())
                    .map_err(|error| format!("{key:?} is not a valid identifier: {error}"))
            };
            let vanilla = identifier(vanilla)?;
            let steel = identifier(steel)?;
            if remap.keys.insert(vanilla.clone(), steel).is_some() {
                return Err(format!("{vanilla} is remapped more than once"));
            }
        }
        Ok(remap)
    }

    fn apply(&self, dimension: String) -> String {
        self.keys.get(&dimension).cloned().unwrap_or(dimension)
    }
}

/// Imports every vanilla map that Steel does not already have.
///
/// Steel's id counter is raised past every vanilla map id before any map is
/// written, so a run that stops halfway never lets Steel hand out an imported id.
pub async fn convert(options: &ConvertOptions) -> Result<ConversionReport, ConvertError> {
    check_steel_world(&options.steel_world)?;
    let vanilla = VanillaMaps::find(&options.vanilla_world)?;
    let files = MapFiles::new(Some(&options.steel_world));
    let previous_last_id = files
        .load_index()
        .await
        .map_err(ConvertError::SteelIndex)?
        .last_map_id();

    let mut warnings = Vec::new();
    let vanilla_last_id = match &vanilla.index {
        Some(path) => read_vanilla_index(path).await.unwrap_or_else(|warning| {
            warnings.push(format!("{}: {warning}", path.display()));
            MapIndex::default().last_map_id()
        }),
        None => MapIndex::default().last_map_id(),
    };
    let highest_map_id = vanilla.maps.keys().next_back().copied();
    let last_id = highest_map_id
        .map_or(vanilla_last_id, |id| id.max(vanilla_last_id))
        .max(previous_last_id);
    if !options.dry_run && last_id > previous_last_id {
        files
            .save_index(&MapIndex::new(last_id))
            .await
            .map_err(ConvertError::SteelIndex)?;
    }

    let mut report = ConversionReport {
        dry_run: options.dry_run,
        layout: vanilla.layout,
        vanilla_folder: vanilla.folder.clone(),
        steel_world: options.steel_world.clone(),
        imported: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
        warnings,
        previous_last_id,
        last_id,
    };
    for (&id, path) in &vanilla.maps {
        match files.load_map(MapId::new(id)) {
            Ok(Some(_)) => {
                report.skipped.push(SkippedMap {
                    id,
                    unreadable: None,
                });
                continue;
            }
            Err(error) => {
                report.skipped.push(SkippedMap {
                    id,
                    unreadable: Some(error.to_string()),
                });
                continue;
            }
            Ok(None) => {}
        }
        match import_map(&files, id, path, options).await {
            Ok(notes) => report.imported.push(ImportedMap { id, notes }),
            Err(reason) => report.failed.push(FailedMap { id, reason }),
        }
    }
    Ok(report)
}

fn check_steel_world(world: &Path) -> Result<(), ConvertError> {
    if !world.is_dir() {
        return Err(ConvertError::NotADirectory(world.to_owned()));
    }
    if !world.join(STEEL_LEVEL_FILE).is_file() {
        return Err(ConvertError::NotASteelWorld(world.to_owned()));
    }
    Ok(())
}

/// Reads, fixes, and decodes one vanilla map, then writes it unless this is a dry run.
async fn import_map(
    files: &MapFiles,
    id: i32,
    path: &Path,
    options: &ConvertOptions,
) -> Result<Vec<String>, MapFailure> {
    let bytes = fs::read(path)
        .await
        .map_err(|error| MapFailure::Io(format!("reading {}: {error}", path.display())))?;
    let DecodedMap { mut data, notes } = read_vanilla_map(&bytes)?;
    data.dimension = options.dimension_remap.apply(data.dimension);
    if !options.dry_run {
        files
            .save_map(MapId::new(id), &data)
            .await
            .map_err(|error| MapFailure::Io(format!("writing the Steel map: {error}")))?;
    }
    Ok(notes)
}

/// What vanilla 26.3 would hold after loading this map file.
fn read_vanilla_map(bytes: &[u8]) -> Result<DecodedMap, MapFailure> {
    let root = read_saved_data(bytes).map_err(MapFailure::InvalidFile)?;
    let version = data_version(&root);
    if version > DATA_VERSION {
        return Err(MapFailure::NewerDataVersion(version));
    }
    let fixed = fix_map_data(root, version).map_err(|error| match error {
        FixError::RejectedByVanilla(reason) => MapFailure::RejectedByVanilla(reason),
        FixError::Unsupported(reason) => MapFailure::Unsupported(reason),
    })?;
    decode_map_data(fixed.get("data")).map_err(MapFailure::RejectedByVanilla)
}

/// The last id vanilla's counter holds, or why vanilla would count from `-1`.
async fn read_vanilla_index(path: &Path) -> Result<i32, String> {
    let bytes = fs::read(path).await.map_err(|error| error.to_string())?;
    let root = read_saved_data(&bytes)?;
    let version = data_version(&root);
    if version > DATA_VERSION {
        return Err(format!(
            "saved with data version {version}, newer than Steel supports; ignoring it"
        ));
    }
    decode_map_index(&fix_map_index(root, version))
        .map_err(|reason| format!("{reason}, so vanilla counts from -1"))
}

#[cfg(test)]
mod tests;
