//! Where a vanilla world keeps its maps.
//!
//! Vanilla 26.3 reads `data/minecraft/maps/<id>.dat` and the counter
//! `data/minecraft/maps/last_id.dat`. Worlds saved before data version 4772 use
//! `data/map_<id>.dat` and `data/idcounts.dat`; vanilla's `DimensionStorageFileFix`
//! moves those files on upgrade, and this module finds the maps that move would read.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::ConvertError;

/// File extension of vanilla saved data.
const SAVED_DATA_EXTENSION: &str = ".dat";
/// Prefix of a map file in the legacy layout.
const LEGACY_MAP_PREFIX: &str = "map_";
/// The id counter in the legacy layout.
const LEGACY_INDEX_FILE: &str = "idcounts.dat";
/// The id counter in the namespaced layout.
const NAMESPACED_INDEX_FILE: &str = "last_id.dat";

/// The two vanilla map layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VanillaLayout {
    /// `data/minecraft/maps/<id>.dat` and `last_id.dat`, read by vanilla 26.3.
    Namespaced,
    /// `data/map_<id>.dat` and `idcounts.dat`, from before data version 4772.
    Legacy,
}

impl fmt::Display for VanillaLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Namespaced => "data/minecraft/maps/<id>.dat layout",
            Self::Legacy => "legacy data/map_<id>.dat layout",
        })
    }
}

/// The map files a vanilla world holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VanillaMaps {
    pub(crate) layout: VanillaLayout,
    /// The folder the files were found in.
    pub(crate) folder: PathBuf,
    /// Map files by id.
    pub(crate) maps: BTreeMap<i32, PathBuf>,
    /// The id counter, when the world has one.
    pub(crate) index: Option<PathBuf>,
}

impl VanillaMaps {
    /// Finds the maps of the vanilla world stored at `world`.
    pub(crate) fn find(world: &Path) -> Result<Self, ConvertError> {
        if !world.is_dir() {
            return Err(ConvertError::NotADirectory(world.to_owned()));
        }
        let data = world.join("data");
        let namespaced = Self::scan(
            VanillaLayout::Namespaced,
            &data.join("minecraft").join("maps"),
        )?;
        let legacy = Self::scan(VanillaLayout::Legacy, &data)?;
        match (namespaced.is_empty(), legacy.is_empty()) {
            (false, false) => Err(ConvertError::BothLayouts(world.to_owned())),
            (false, true) => Ok(namespaced),
            (true, false) => Ok(legacy),
            (true, true) => Err(ConvertError::NoVanillaMaps(world.to_owned())),
        }
    }

    const fn is_empty(&self) -> bool {
        self.maps.is_empty() && self.index.is_none()
    }

    fn scan(layout: VanillaLayout, folder: &Path) -> Result<Self, ConvertError> {
        let mut found = Self {
            layout,
            folder: folder.to_owned(),
            maps: BTreeMap::new(),
            index: None,
        };
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
            Err(error) => return Err(ConvertError::Io(folder.to_owned(), error)),
        };
        for entry in entries {
            let entry = entry.map_err(|error| ConvertError::Io(folder.to_owned(), error))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name == layout.index_file() {
                found.index = Some(path);
            } else if let Some(id) = layout.map_id(name) {
                found.maps.insert(id, path);
            }
        }
        Ok(found)
    }
}

impl VanillaLayout {
    const fn index_file(self) -> &'static str {
        match self {
            Self::Namespaced => NAMESPACED_INDEX_FILE,
            Self::Legacy => LEGACY_INDEX_FILE,
        }
    }

    /// The id of a map file vanilla 26.3 reads in this layout.
    ///
    /// Vanilla names maps with `Integer.toString`, so other spellings of a
    /// number are never read. The legacy layout only moves `map_(\d+).dat`.
    fn map_id(self, file_name: &str) -> Option<i32> {
        let stem = file_name.strip_suffix(SAVED_DATA_EXTENSION)?;
        let id_text = match self {
            Self::Namespaced => stem,
            Self::Legacy => stem
                .strip_prefix(LEGACY_MAP_PREFIX)
                .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_digit()))?,
        };
        let id = id_text.parse::<i32>().ok()?;
        (id.to_string() == id_text).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::VanillaLayout;

    #[test]
    fn only_file_names_vanilla_reads_are_maps() {
        let namespaced = |name| VanillaLayout::Namespaced.map_id(name);
        assert_eq!(namespaced("7.dat"), Some(7));
        assert_eq!(namespaced("-3.dat"), Some(-3));
        for ignored in [
            "07.dat",
            "+7.dat",
            "-0.dat",
            "7.dat_old",
            "last_id.dat",
            "2147483648.dat",
        ] {
            assert_eq!(namespaced(ignored), None, "{ignored}");
        }

        let legacy = |name| VanillaLayout::Legacy.map_id(name);
        assert_eq!(legacy("map_0.dat"), Some(0));
        assert_eq!(legacy("map_12.dat"), Some(12));
        for ignored in [
            "map_-1.dat",
            "map_007.dat",
            "map_+1.dat",
            "12.dat",
            "map_.dat",
        ] {
            assert_eq!(legacy(ignored), None, "{ignored}");
        }
    }
}
