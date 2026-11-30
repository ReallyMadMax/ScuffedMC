//! Fixes to the map fields themselves: dimension ids, block positions, and field names.

use std::convert::Infallible;

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::nbt_collection_values;

use super::dynamic::{rename_and_fix_field, rename_field, update_field};
use super::for_each_typed_banner;
use crate::java::JavaNumber;

/// `LegacyDimensionIdFix.fixDimensionId`: numeric ids become world keys.
pub(super) fn fix_legacy_dimension_id(data: &mut NbtCompound) {
    update_field(data, "dimension", |dimension| {
        let Some(id) = JavaNumber::from_tag(&dimension) else {
            return dimension;
        };
        let key = match id.int_value() {
            -1 => "minecraft:the_nether",
            1 => "minecraft:the_end",
            _ => "minecraft:overworld",
        };
        NbtTag::String(key.into())
    });
}

/// `MapBannerBlockPosFormatFix`: banner `Pos` compounds become int arrays.
pub(super) fn fix_banner_block_pos_format(data: &mut NbtCompound) {
    let _ = for_each_typed_banner(data, |banner| {
        update_field(banner, "Pos", fix_block_pos);
        Ok(())
    });
}

/// The map part of `BlockPosFormatAndRenamesFix`, which works on the untyped tree.
pub(super) fn fix_block_pos_format_and_renames(root: &mut NbtCompound) {
    let Some(NbtTag::Compound(data)) = root.get_mut("data") else {
        return;
    };
    update_field(data, "frames", |frames| {
        rebuild_list(&frames, |frame| {
            let Ok(()) = rename_and_fix_field(frame, "Pos", "pos", |pos| {
                Ok::<_, Infallible>(Some(fix_block_pos(pos)))
            });
            rename_field(frame, "Rotation", "rotation");
            rename_field(frame, "EntityId", "entity_id");
        })
    });
    update_field(data, "banners", |banners| {
        rebuild_list(&banners, |banner| {
            rename_field(banner, "Pos", "pos");
            rename_field(banner, "Color", "color");
            rename_field(banner, "Name", "name");
        })
    });
}

/// `Dynamic.createList(asStream().map(...))`: a value that is not a list becomes empty.
fn rebuild_list(list: &NbtTag, mut fix: impl FnMut(&mut NbtTag)) -> NbtTag {
    let mut elements = nbt_collection_values(list).unwrap_or_default();
    for element in &mut elements {
        fix(element);
    }
    NbtTag::List(NbtList::from(elements))
}

/// `ExtraDataFixUtils.fixBlockPos`: `{X, Y, Z}` numbers become an int array.
fn fix_block_pos(pos: NbtTag) -> NbtTag {
    let NbtTag::Compound(compound) = &pos else {
        return pos;
    };
    let coordinate = |axis: &str| {
        compound
            .get(axis)
            .and_then(JavaNumber::from_tag)
            .map(JavaNumber::int_value)
    };
    match (coordinate("X"), coordinate("Y"), coordinate("Z")) {
        (Some(x), Some(y), Some(z)) => NbtTag::IntArray(vec![x, y, z]),
        _ => pos,
    }
}
