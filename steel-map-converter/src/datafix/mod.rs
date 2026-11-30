//! The vanilla datafixes that touch saved map data and the map index.
//!
//! Vanilla registers saved maps as `DataFixTypes.SAVED_DATA_MAP_DATA` and the
//! id counter as `SAVED_DATA_MAP_INDEX`. These are the fixes DFU runs on them,
//! including the text-component fixes that reach banner names. DFU works on
//! typed views of the data, so a fix only touches fields that parse as the
//! schema expects; the helpers here mirror which fields that is.

mod dynamic;
mod map_data;
mod text;

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::nbt_collection_values;

use dynamic::set_field;

/// Vanilla `DataFixUtils.makeKey`: sub-versions order between whole versions.
const SUB_VERSIONS_PER_VERSION: i64 = 10;

/// `MapIdFix`, which wraps `idcounts.dat` in a `data` compound.
const MAP_ID_FIX: FixVersion = FixVersion::new(1925);
/// `LegacyDimensionIdFix`.
const LEGACY_DIMENSION_ID_FIX: FixVersion = FixVersion::new(2537);
/// `MapBannerBlockPosFormatFix`, registered in sub-version 3807.1.
const MAP_BANNER_BLOCK_POS_FORMAT_FIX: FixVersion = FixVersion::with_sub_version(3807, 1);
/// `BlockPosFormatAndRenamesFix`.
const BLOCK_POS_FORMAT_AND_RENAMES_FIX: FixVersion = FixVersion::new(3813);

/// The schema version a vanilla fix is registered under.
#[derive(Debug, Clone, Copy)]
struct FixVersion {
    version: i32,
    sub_version: i32,
}

impl FixVersion {
    const fn new(version: i32) -> Self {
        Self::with_sub_version(version, 0)
    }

    const fn with_sub_version(version: i32, sub_version: i32) -> Self {
        Self {
            version,
            sub_version,
        }
    }

    /// Whether DFU runs this fix on data saved at `data_version`.
    ///
    /// Saved data has no sub-version, so a fix in `3807.1` still runs on 3807 data.
    const fn applies_to(self, data_version: i32) -> bool {
        (data_version as i64) * SUB_VERSIONS_PER_VERSION
            < (self.version as i64) * SUB_VERSIONS_PER_VERSION + self.sub_version as i64
    }
}

/// Why a map's datafixes could not produce what vanilla would.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixError {
    /// Vanilla's datafixer throws on this data, so vanilla never loads the map.
    RejectedByVanilla(String),
    /// Vanilla would fix this data, but Steel has not ported what that needs.
    Unsupported(String),
}

/// Runs `DataFixTypes.SAVED_DATA_MAP_DATA` from `data_version` to 26.3 on a whole file root.
pub(crate) fn fix_map_data(
    mut root: NbtCompound,
    data_version: i32,
) -> Result<NbtCompound, FixError> {
    if let Some(NbtTag::Compound(data)) = root.get_mut("data") {
        if LEGACY_DIMENSION_ID_FIX.applies_to(data_version) {
            map_data::fix_legacy_dimension_id(data);
        }
        if MAP_BANNER_BLOCK_POS_FORMAT_FIX.applies_to(data_version) {
            map_data::fix_banner_block_pos_format(data);
        }
    }
    if BLOCK_POS_FORMAT_AND_RENAMES_FIX.applies_to(data_version) {
        map_data::fix_block_pos_format_and_renames(&mut root);
    }
    if let Some(NbtTag::Compound(data)) = root.get_mut("data") {
        text::fix_banner_names(data, data_version)?;
    }
    Ok(root)
}

/// Runs `DataFixTypes.SAVED_DATA_MAP_INDEX` from `data_version` to 26.3 on a whole file root.
pub(crate) fn fix_map_index(root: NbtCompound, data_version: i32) -> NbtCompound {
    if !MAP_ID_FIX.applies_to(data_version) {
        return root;
    }
    let mut wrapped = NbtCompound::new();
    set_field(&mut wrapped, "data", NbtTag::Compound(root));
    wrapped
}

/// Runs `fix` on every banner when DFU can type the `banners` list.
///
/// Every map-data schema types `banners` as a list of compounds; a list holding
/// anything else stays untyped, so no typed fix reaches any of its banners.
fn for_each_typed_banner(
    data: &mut NbtCompound,
    mut fix: impl FnMut(&mut NbtCompound) -> Result<(), FixError>,
) -> Result<(), FixError> {
    let Some(banners) = data.get_mut("banners") else {
        return Ok(());
    };
    let Some(mut compounds) = nbt_collection_values(banners).and_then(|values| {
        values
            .into_iter()
            .map(|banner| match banner {
                NbtTag::Compound(banner) => Some(banner),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
    }) else {
        return Ok(());
    };
    if compounds.is_empty() {
        return Ok(());
    }
    for banner in &mut compounds {
        fix(banner)?;
    }
    *banners = NbtTag::List(NbtList::Compound(compounds));
    Ok(())
}

#[cfg(test)]
mod tests;
