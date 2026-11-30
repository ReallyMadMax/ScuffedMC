//! Vanilla's map codecs as `SavedDataStorage` applies them.
//!
//! Vanilla parses saved data with `resultOrPartial`, so a field that fails to
//! decode only loses the map when the codec has no partial value for it.
//! Optional fields fall back to their defaults, list elements that fail are
//! dropped, and a block position with extra ints keeps the first three.

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_core::map::storage::{
    MapIndex, PersistentMapBanner, PersistentMapData, PersistentMapFrame,
};
use steel_core::map::{MAP_COLOR_COUNT, MAX_SCALE};
use steel_registry::DyeColor;
use steel_utils::Identifier;
use steel_utils::nbt::nbt_collection_values;
use text_components::TextComponent;

use crate::java::JavaNumber;

/// Ints in vanilla `BlockPos.CODEC`'s fixed-size stream.
const BLOCK_POS_INTS: usize = 3;

/// A map as vanilla 26.3 would hold it after loading, plus what the lenient load changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DecodedMap {
    pub(crate) data: PersistentMapData,
    /// Fields vanilla dropped or replaced while loading.
    pub(crate) notes: Vec<String>,
}

/// Reads a fixed map file's `data` the way `MapItemSavedData.CODEC` does.
///
/// Returns the reason when vanilla would fail to load the map.
pub(crate) fn decode_map_data(data: Option<&NbtTag>) -> Result<DecodedMap, String> {
    let Some(NbtTag::Compound(data)) = data else {
        return Err("has no `data` compound".to_owned());
    };
    let mut notes = Vec::new();
    let dimension = decode_dimension(data)?;
    let x_center = required_int(data, "xCenter")?;
    let z_center = required_int(data, "zCenter")?;
    let colors = decode_colors(data, &mut notes)?;
    let scale = decode_scale(data, &mut notes);
    let tracking_position = optional_bool(data, "trackingPosition", true, &mut notes);
    let unlimited_tracking = optional_bool(data, "unlimitedTracking", false, &mut notes);
    let locked = optional_bool(data, "locked", false, &mut notes);
    let banners = optional_list(data, "banners", &mut notes)
        .into_iter()
        .enumerate()
        .filter_map(|(index, banner)| decode_banner(index, &banner, &mut notes))
        .collect();
    let frames = optional_list(data, "frames", &mut notes)
        .into_iter()
        .enumerate()
        .filter_map(|(index, frame)| decode_frame(index, &frame, &mut notes))
        .collect();
    Ok(DecodedMap {
        data: PersistentMapData {
            dimension,
            x_center,
            z_center,
            scale,
            colors,
            tracking_position,
            unlimited_tracking,
            locked,
            banners,
            frames,
        },
        notes,
    })
}

/// Reads a fixed `last_id` file the way `MapIndex.CODEC` does.
///
/// An error means vanilla would log it and count from `-1`, as for a missing file.
pub(crate) fn decode_map_index(root: &NbtCompound) -> Result<i32, String> {
    let Some(NbtTag::Compound(data)) = root.get("data") else {
        return Err("has no `data` compound".to_owned());
    };
    match data.get("map") {
        None => Ok(MapIndex::default().last_map_id()),
        Some(tag) => JavaNumber::from_tag(tag)
            .map(JavaNumber::int_value)
            .ok_or_else(|| "`map` is not a number".to_owned()),
    }
}

/// `Level.RESOURCE_KEY_CODEC`: a string identifier, defaulting to the `minecraft` namespace.
fn decode_dimension(data: &NbtCompound) -> Result<String, String> {
    let Some(NbtTag::String(dimension)) = data.get("dimension") else {
        return Err("`dimension` is missing or not a string".to_owned());
    };
    let dimension = dimension.to_str();
    dimension
        .parse::<Identifier>()
        .map(|identifier| identifier.to_string())
        .map_err(|error| format!("`dimension` {dimension:?} is not a valid identifier: {error}"))
}

fn required_int(compound: &NbtCompound, field: &str) -> Result<i32, String> {
    compound
        .get(field)
        .and_then(JavaNumber::from_tag)
        .map(JavaNumber::int_value)
        .ok_or_else(|| format!("`{field}` is missing or not a number"))
}

/// `Codec.BYTE_BUFFER`: a byte array or any numeric collection; other lengths load blank.
fn decode_colors(data: &NbtCompound, notes: &mut Vec<String>) -> Result<Vec<u8>, String> {
    let colors = match data.get("colors") {
        Some(NbtTag::ByteArray(bytes)) => bytes.clone(),
        Some(tag) => nbt_collection_values(tag)
            .ok_or_else(|| "`colors` is not a list".to_owned())?
            .iter()
            .map(|value| JavaNumber::from_tag(value).map(|number| number.byte_value() as u8))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "`colors` has elements that are not numbers".to_owned())?,
        None => return Err("`colors` is missing".to_owned()),
    };
    if colors.len() == MAP_COLOR_COUNT {
        return Ok(colors);
    }
    notes.push(format!(
        "colors had {} bytes instead of {MAP_COLOR_COUNT}, so the map loads blank",
        colors.len()
    ));
    Ok(vec![0; MAP_COLOR_COUNT])
}

/// `Codec.BYTE` with default `0`, then vanilla's `Mth.clamp(scale, 0, 4)`.
fn decode_scale(data: &NbtCompound, notes: &mut Vec<String>) -> i8 {
    let scale = match data.get("scale") {
        None => 0,
        Some(tag) => JavaNumber::from_tag(tag).map_or_else(
            || {
                notes.push("`scale` is not a number, so it defaults to 0".to_owned());
                0
            },
            JavaNumber::byte_value,
        ),
    };
    let clamped = scale.clamp(0, MAX_SCALE as i8);
    if clamped != scale {
        notes.push(format!("scale {scale} clamped to {clamped}"));
    }
    clamped
}

/// `Codec.BOOL` with a default; `NbtOps` reads any nonzero number as true.
fn optional_bool(
    compound: &NbtCompound,
    field: &str,
    default: bool,
    notes: &mut Vec<String>,
) -> bool {
    let Some(tag) = compound.get(field) else {
        return default;
    };
    JavaNumber::from_tag(tag).map_or_else(
        || {
            notes.push(format!(
                "`{field}` is not a number, so it defaults to {default}"
            ));
            default
        },
        |number| number.double_value() != 0.0,
    )
}

fn optional_list(compound: &NbtCompound, field: &str, notes: &mut Vec<String>) -> Vec<NbtTag> {
    let Some(tag) = compound.get(field) else {
        return Vec::new();
    };
    nbt_collection_values(tag).unwrap_or_else(|| {
        notes.push(format!("`{field}` is not a list, so it is empty"));
        Vec::new()
    })
}

/// `MapBanner.CODEC`: `pos` is required; `color` and `name` are lenient.
fn decode_banner(
    index: usize,
    banner: &NbtTag,
    notes: &mut Vec<String>,
) -> Option<PersistentMapBanner> {
    let NbtTag::Compound(banner) = banner else {
        notes.push(format!("banner #{index} dropped: not a compound"));
        return None;
    };
    let pos = match decode_block_pos(banner, "pos") {
        Ok(pos) => pos,
        Err(reason) => {
            notes.push(format!("banner #{index} dropped: {reason}"));
            return None;
        }
    };
    if let Some(ints) = pos.extra_ints {
        notes.push(format!(
            "banner #{index} position had {ints} ints; vanilla keeps the first three"
        ));
    }
    let color = banner.get("color").map_or(DyeColor::White, |tag| {
        dye_color(tag).unwrap_or_else(|| {
            notes.push(format!(
                "banner #{index} color is not a dye name, so it is white"
            ));
            DyeColor::White
        })
    });
    let name = banner.get("name").and_then(|name| {
        let decoded = TextComponent::from_nbt(name);
        if decoded.is_none() {
            notes.push(format!(
                "banner #{index} name dropped: not a valid text component"
            ));
        }
        decoded
    });
    Some(PersistentMapBanner {
        pos: pos.value,
        color: color.serialized_name().to_owned(),
        name: name.as_ref().map(PersistentMapBanner::encode_name),
    })
}

/// `DyeColor.CODEC`: a serialized dye name.
fn dye_color(tag: &NbtTag) -> Option<DyeColor> {
    let NbtTag::String(name) = tag else {
        return None;
    };
    DyeColor::from_serialized_name(&name.to_str())
}

/// `MapFrame.CODEC`: every field is required.
fn decode_frame(
    index: usize,
    frame: &NbtTag,
    notes: &mut Vec<String>,
) -> Option<PersistentMapFrame> {
    let NbtTag::Compound(frame) = frame else {
        notes.push(format!("frame #{index} dropped: not a compound"));
        return None;
    };
    let decoded = decode_block_pos(frame, "pos").and_then(|pos| {
        Ok((
            pos,
            required_int(frame, "rotation")?,
            required_int(frame, "entity_id")?,
        ))
    });
    match decoded {
        Ok((pos, rotation, entity_id)) => {
            if let Some(ints) = pos.extra_ints {
                notes.push(format!(
                    "frame #{index} position had {ints} ints; vanilla keeps the first three"
                ));
            }
            Some(PersistentMapFrame {
                pos: pos.value,
                rotation,
                entity_id,
            })
        }
        Err(reason) => {
            notes.push(format!("frame #{index} dropped: {reason}"));
            None
        }
    }
}

/// A decoded `BlockPos.CODEC` value.
struct BlockPosRead {
    value: [i32; 3],
    /// Length of a longer stream whose first three ints vanilla kept.
    extra_ints: Option<usize>,
}

/// `BlockPos.CODEC`: a fixed-size int stream from any numeric collection.
fn decode_block_pos(compound: &NbtCompound, field: &str) -> Result<BlockPosRead, String> {
    let Some(tag) = compound.get(field) else {
        return Err(format!("no `{field}`"));
    };
    let ints = match tag {
        NbtTag::IntArray(ints) => ints.clone(),
        tag => nbt_collection_values(tag)
            .ok_or_else(|| format!("`{field}` is not a list of ints"))?
            .iter()
            .map(|value| JavaNumber::from_tag(value).map(JavaNumber::int_value))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("`{field}` has elements that are not numbers"))?,
    };
    let Some(&value) = ints.first_chunk::<BLOCK_POS_INTS>() else {
        return Err(format!("`{field}` has fewer than {BLOCK_POS_INTS} ints"));
    };
    Ok(BlockPosRead {
        value,
        extra_ints: (ints.len() > BLOCK_POS_INTS).then_some(ints.len()),
    })
}

#[cfg(test)]
mod tests;
