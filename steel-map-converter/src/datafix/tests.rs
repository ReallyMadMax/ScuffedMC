//! Expected trees are vanilla 26.3's `DataFixTypes.update` output for the same input,
//! printed with `Tag.toString`.

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::nbt::{parse_snbt_compound, to_canonical_snbt};

use super::{FixError, fix_map_data, fix_map_index};
use crate::nbt_file::data_version;

fn root(snbt: &str) -> NbtCompound {
    parse_snbt_compound(snbt).expect("test SNBT parses")
}

fn snbt(root: NbtCompound) -> String {
    to_canonical_snbt(&NbtTag::Compound(root)).expect("fixed tree prints")
}

/// Runs the map fixes on a whole file root and prints the result.
fn fix_map(input: &str) -> Result<String, FixError> {
    let input = root(input);
    let version = data_version(&input);
    fix_map_data(input, version).map(snbt)
}

fn fixed_map(input: &str) -> String {
    fix_map(input).expect("vanilla fixes this map")
}

#[test]
fn legacy_dimension_ids_become_world_keys() {
    let dimension = |tag: &str| {
        fixed_map(&format!("{{data:{{dimension:{tag}}}}}"))
            .trim_start_matches("{data:{dimension:")
            .trim_end_matches("}}")
            .to_owned()
    };
    assert_eq!(dimension("0b"), r#""minecraft:overworld""#);
    assert_eq!(dimension("-1"), r#""minecraft:the_nether""#);
    assert_eq!(dimension("1L"), r#""minecraft:the_end""#);
    assert_eq!(dimension("5"), r#""minecraft:overworld""#);
    assert_eq!(dimension("2.5d"), r#""minecraft:overworld""#);
    assert_eq!(dimension("-1.5d"), r#""minecraft:the_nether""#);
    assert_eq!(
        dimension(r#""minecraft:the_end""#),
        r#""minecraft:the_end""#
    );

    assert_eq!(
        fixed_map("{DataVersion:2536,data:{dimension:-1}}"),
        r#"{DataVersion:2536,data:{dimension:"minecraft:the_nether"}}"#
    );
    assert_eq!(
        fixed_map("{DataVersion:2537,data:{dimension:-1}}"),
        "{DataVersion:2537,data:{dimension:-1}}",
        "LegacyDimensionIdFix belongs to schema 2537"
    );
}

#[test]
fn old_banner_and_frame_fields_reach_the_26_3_format() {
    assert_eq!(
        fixed_map(
            r#"{DataVersion:1631,data:{banners:[{Pos:{X:1,Y:2,Z:3},Color:"red"}],
            frames:[{Pos:{X:4,Y:5,Z:6},Rotation:90,EntityId:12}]}}"#
        ),
        r#"{DataVersion:1631,data:{banners:[{color:"red",pos:[I;1,2,3]}],frames:[{entity_id:12,pos:[I;4,5,6],rotation:90}]}}"#
    );
}

#[test]
fn banner_positions_are_fixed_through_sub_version_3807_1() {
    let input = r#"data:{banners:[{Pos:{X:1,Y:2.7d,Z:3},Color:"red"},{Pos:{X:1,Y:2}},{Pos:[I;4,5,6]}],
        frames:[{Pos:{X:4,Y:5,Z:6},Rotation:90,EntityId:12},{Pos:{X:4,Y:5},Rotation:90,EntityId:13},5]}"#;
    assert_eq!(
        fixed_map(&format!("{{DataVersion:3807,{input}}}")),
        r#"{DataVersion:3807,data:{banners:[{color:"red",pos:[I;1,2,3]},{pos:{X:1,Y:2}},{pos:[I;4,5,6]}],frames:[{entity_id:12,pos:[I;4,5,6],rotation:90},{entity_id:13,pos:{X:4,Y:5},rotation:90},5]}}"#
    );
    assert_eq!(
        fixed_map("{DataVersion:3808,data:{banners:[{Pos:{X:1,Y:2,Z:3}}]}}"),
        "{DataVersion:3808,data:{banners:[{pos:{X:1,Y:2,Z:3}}]}}",
        "3808 data is past MapBannerBlockPosFormatFix but still gets the rename"
    );
}

#[test]
fn a_banner_list_dfu_cannot_type_skips_the_typed_position_fix() {
    assert_eq!(
        fixed_map(r#"{DataVersion:2600,data:{banners:[{Pos:{X:1,Y:2,Z:3},Color:"red"},"junk"]}}"#),
        r#"{DataVersion:2600,data:{banners:[{color:"red",pos:{X:1,Y:2,Z:3}},"junk"]}}"#
    );
}

#[test]
fn renames_overwrite_and_rebuild_lists_like_dynamic() {
    assert_eq!(
        fixed_map(
            r#"{DataVersion:3812,data:{banners:[{Pos:[I;1,2,3],pos:[I;9,9,9],Color:"red",color:"blue"}],frames:"x"}}"#
        ),
        r#"{DataVersion:3812,data:{banners:[{color:"red",pos:[I;1,2,3]}],frames:[]}}"#
    );
    assert_eq!(
        fixed_map("{DataVersion:3813,data:{frames:[{Pos:{X:4,Y:5,Z:6},Rotation:90,EntityId:12}]}}"),
        "{DataVersion:3813,data:{frames:[{EntityId:12,Pos:{X:4,Y:5,Z:6},Rotation:90}]}}",
        "BlockPosFormatAndRenamesFix belongs to schema 3813"
    );
}

#[test]
fn a_root_without_data_is_left_alone() {
    assert_eq!(fixed_map("{DataVersion:2600}"), "{DataVersion:2600}");
    assert_eq!(
        fixed_map(r#"{DataVersion:2600,data:"notacompound"}"#),
        r#"{DataVersion:2600,data:"notacompound"}"#
    );
}

#[test]
fn indexes_before_1925_are_wrapped_in_data() {
    let fix = |input: &str| {
        let input = root(input);
        let version = data_version(&input);
        snbt(fix_map_index(input, version))
    };
    assert_eq!(fix("{map:5s}"), "{data:{map:5s}}");
    assert_eq!(
        fix("{DataVersion:1924,map:5}"),
        "{data:{DataVersion:1924,map:5}}"
    );
    assert_eq!(
        fix("{DataVersion:1925,data:{map:5}}"),
        "{DataVersion:1925,data:{map:5}}"
    );
}
