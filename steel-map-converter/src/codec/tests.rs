//! Expected values come from running vanilla 26.3's `MapItemSavedData.CODEC` and
//! `MapIndex.CODEC` on the same inputs.

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_core::map::MAP_COLOR_COUNT;
use steel_core::map::storage::{PersistentMapBanner, PersistentMapFrame};
use steel_utils::nbt::parse_snbt_compound;
use text_components::TextComponent;

use super::{DecodedMap, decode_map_data, decode_map_index};

const BASE: &str = r#"dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[B;1b]"#;

fn compound(snbt: &str) -> NbtCompound {
    parse_snbt_compound(snbt).expect("test SNBT parses")
}

fn decode(fields: &str) -> Result<DecodedMap, String> {
    decode_map_data(Some(&NbtTag::Compound(compound(&format!("{{{fields}}}")))))
}

fn decoded(fields: &str) -> DecodedMap {
    decode(fields).expect("vanilla loads this map")
}

/// Notes other than the blank-colors one every [`BASE`] map gets.
fn marker_notes(map: &DecodedMap) -> Vec<&str> {
    map.notes
        .iter()
        .map(String::as_str)
        .filter(|note| !note.starts_with("colors"))
        .collect()
}

#[test]
fn a_well_formed_map_keeps_every_field() {
    let mut colors = vec![0_u8; MAP_COLOR_COUNT];
    colors[0] = 5;
    colors[MAP_COLOR_COUNT - 1] = 0x80;
    let colors_snbt = colors
        .iter()
        .map(|byte| format!("{}b", *byte as i8))
        .collect::<Vec<_>>()
        .join(",");
    let map = decoded(&format!(
        r#"dimension:"minecraft:the_nether",xCenter:-64,zCenter:192,scale:2b,
        trackingPosition:0b,unlimitedTracking:1b,locked:1b,colors:[B;{colors_snbt}],
        banners:[{{pos:[I;1,2,3],color:"lime",name:{{text:"Base"}}}}],
        frames:[{{pos:[I;4,5,6],rotation:90,entity_id:12}}]"#
    ));
    assert_eq!(map.notes, Vec::<String>::new());
    let data = map.data;
    assert_eq!(data.dimension, "minecraft:the_nether");
    assert_eq!((data.x_center, data.z_center, data.scale), (-64, 192, 2));
    assert!(!data.tracking_position && data.unlimited_tracking && data.locked);
    assert_eq!(data.colors, colors);
    assert_eq!(
        data.banners,
        vec![PersistentMapBanner {
            pos: [1, 2, 3],
            color: "lime".to_owned(),
            name: Some(PersistentMapBanner::encode_name(&TextComponent::plain(
                "Base"
            ))),
        }]
    );
    assert_eq!(
        data.frames,
        vec![PersistentMapFrame {
            pos: [4, 5, 6],
            rotation: 90,
            entity_id: 12,
        }]
    );
}

#[test]
fn defaults_match_the_codec() {
    let data = decoded(BASE).data;
    assert_eq!(data.scale, 0);
    assert!(data.tracking_position && !data.unlimited_tracking && !data.locked);
    assert!(data.banners.is_empty() && data.frames.is_empty());
}

#[test]
fn numbers_narrow_like_java_and_scale_is_clamped() {
    let data =
        decoded(r#"dimension:"overworld",xCenter:1.9d,zCenter:-1.9f,colors:[B;],scale:300"#).data;
    assert_eq!(data.dimension, "minecraft:overworld");
    assert_eq!((data.x_center, data.z_center), (1, -1));
    assert_eq!(data.scale, 4, "(byte) 300 is 44, clamped to 4");
    assert_eq!(decoded(&format!("{BASE},scale:-5b")).data.scale, 0);
    assert_eq!(decoded(&format!("{BASE},scale:3.9f")).data.scale, 3);
}

#[test]
fn invalid_optional_fields_fall_back_to_their_defaults() {
    let map = decoded(&format!(
        r#"{BASE},scale:"x",trackingPosition:"yes",banners:"nope",frames:5"#
    ));
    assert_eq!(map.data.scale, 0);
    assert!(map.data.tracking_position);
    assert!(map.data.banners.is_empty() && map.data.frames.is_empty());
    assert_eq!(marker_notes(&map).len(), 4, "{:?}", map.notes);
}

#[test]
fn booleans_are_any_nonzero_number() {
    let data = decoded(&format!(
        "{BASE},trackingPosition:0,unlimitedTracking:5L,locked:0.5f"
    ))
    .data;
    assert!(!data.tracking_position && data.unlimited_tracking && data.locked);
}

#[test]
fn colors_of_the_wrong_size_load_blank_but_must_be_numbers() {
    let blank = decoded(r#"dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[1,2,300]"#);
    assert_eq!(blank.data.colors, vec![0; MAP_COLOR_COUNT]);
    assert_eq!(blank.notes.len(), 1);
    let ints = (0..MAP_COLOR_COUNT)
        .map(|index| {
            if index == 1 {
                "300".to_owned()
            } else {
                "1".to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let from_ints = decoded(&format!(
        r#"dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[I;{ints}]"#
    ));
    assert_eq!(
        from_ints.data.colors[..2],
        [1, 44],
        "ints narrow with byteValue"
    );

    let fields = r#"dimension:"minecraft:overworld",xCenter:0,zCenter:0"#;
    assert!(decode(fields).is_err());
    assert!(decode(&format!(r#"{fields},colors:"abc""#)).is_err());
    assert!(decode(&format!(r#"{fields},colors:[1,"a"]"#)).is_err());
}

#[test]
fn required_fields_lose_the_map() {
    assert!(decode(r#"dimension:"minecraft:overworld",zCenter:0,colors:[B;]"#).is_err());
    assert!(
        decode(r#"dimension:"minecraft:overworld",xCenter:"0",zCenter:0,colors:[B;]"#).is_err()
    );
    assert!(decode(r#"dimension:"Bad Name",xCenter:0,zCenter:0,colors:[B;]"#).is_err());
    assert!(decode("dimension:-1,xCenter:0,zCenter:0,colors:[B;]").is_err());
    assert!(decode_map_data(None).is_err());
    assert!(decode_map_data(Some(&NbtTag::String("x".into()))).is_err());
}

#[test]
fn banners_keep_what_vanilla_salvages() {
    let map = decoded(&format!(
        r#"{BASE},banners:[{{pos:[I;1,2,3],color:"chartreuse"}},{{pos:[I;4,5,6],color:3}},
        {{color:"red"}},{{pos:[I;7,8,9,10],color:"blue"}},{{pos:[I;1,2],color:"blue"}},
        {{pos:[I;11,12,13],name:{{text:"ok"}}}},{{pos:[I;14,15,16],name:{{nottext:1}}}},
        {{pos:[17,18,19L]}},"junk"]"#
    ));
    let banners = map
        .data
        .banners
        .iter()
        .map(|banner| (banner.pos, banner.color.as_str(), banner.name.is_some()))
        .collect::<Vec<_>>();
    assert_eq!(
        banners,
        vec![
            ([1, 2, 3], "white", false),
            ([4, 5, 6], "white", false),
            ([7, 8, 9], "blue", false),
            ([11, 12, 13], "white", true),
            ([14, 15, 16], "white", false),
            ([17, 18, 19], "white", false),
        ]
    );
    assert_eq!(marker_notes(&map).len(), 7, "{:?}", map.notes);
}

#[test]
fn frames_need_every_field() {
    let map = decoded(&format!(
        "{BASE},frames:[{{pos:[I;1,2,3],rotation:90,entity_id:4}},{{pos:[I;1,2,3],rotation:90}},
        {{pos:[I;5,6,7],rotation:180,entity_id:9}},{{pos:[I;8,9],rotation:0,entity_id:1}},
        {{pos:[I;1,1,1],rotation:\"x\",entity_id:1}}]"
    ));
    let frames = map
        .data
        .frames
        .iter()
        .map(|frame| (frame.pos, frame.rotation, frame.entity_id))
        .collect::<Vec<_>>();
    assert_eq!(frames, vec![([1, 2, 3], 90, 4), ([5, 6, 7], 180, 9)]);
    assert_eq!(marker_notes(&map).len(), 3, "{:?}", map.notes);
}

#[test]
fn the_index_counts_from_minus_one_when_vanilla_cannot_read_it() {
    let index = |snbt: &str| decode_map_index(&compound(snbt));
    assert_eq!(index("{data:{map:5s}}"), Ok(5));
    assert_eq!(index("{data:{map:7.9d}}"), Ok(7));
    assert_eq!(index("{data:{}}"), Ok(-1));
    assert!(index(r#"{data:{map:"x"}}"#).is_err());
    assert!(index("{DataVersion:5023}").is_err());
}
