use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use flate2::Compression;
use flate2::write::GzEncoder;
use simdnbt::owned::{BaseNbt, Nbt};
use steel_core::map::storage::{MapFiles, MapIndex, PersistentMapBanner, PersistentMapData};
use steel_core::map::{MAP_COLOR_COUNT, MapItemSavedData};
use steel_registry::DyeColor;
use steel_registry::data_components::components::MapId;
use steel_utils::nbt::{parse_snbt, parse_snbt_compound};
use text_components::TextComponent;

use super::{ConvertOptions, DimensionRemap, convert};
use crate::error::{ConvertError, MapFailure};
use crate::report::ConversionReport;
use crate::vanilla_world::VanillaLayout;

/// A throwaway pair of worlds, removed on drop.
struct Worlds {
    root: PathBuf,
}

impl Worlds {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after the Unix epoch")
            .as_nanos();
        let root = env::temp_dir().join(format!("steel-map-converter-{name}-{unique}"));
        fs::create_dir_all(root.join("vanilla")).expect("vanilla world dir");
        fs::create_dir_all(root.join("steel")).expect("steel world dir");
        fs::write(root.join("steel/level.toml"), "seed = 0\n").expect("level.toml");
        Self { root }
    }

    fn vanilla(&self) -> PathBuf {
        self.root.join("vanilla")
    }

    fn steel(&self) -> PathBuf {
        self.root.join("steel")
    }

    fn steel_files(&self) -> MapFiles {
        MapFiles::new(Some(&self.steel()))
    }

    fn options(&self) -> ConvertOptions {
        ConvertOptions {
            vanilla_world: self.vanilla(),
            steel_world: self.steel(),
            dry_run: false,
            dimension_remap: DimensionRemap::default(),
        }
    }

    /// Writes `snbt` as a gzipped vanilla file at `relative` inside the vanilla world.
    fn write_vanilla(&self, relative: &str, snbt: &str) {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&plain_nbt(snbt)).expect("gzip in memory");
        self.write_vanilla_bytes(relative, &encoder.finish().expect("gzip in memory"));
    }

    fn write_vanilla_bytes(&self, relative: &str, bytes: &[u8]) {
        let path = self.vanilla().join(relative);
        fs::create_dir_all(path.parent().expect("file has a parent")).expect("vanilla dirs");
        fs::write(path, bytes).expect("vanilla file");
    }

    fn write_26_3_map(&self, id: i32, data: &str) {
        self.write_vanilla(
            &format!("data/minecraft/maps/{id}.dat"),
            &format!("{{DataVersion:5023,data:{{{data}}}}}"),
        );
    }

    async fn convert(&self) -> ConversionReport {
        convert(&self.options()).await.expect("conversion runs")
    }
}

impl Drop for Worlds {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn plain_nbt(snbt: &str) -> Vec<u8> {
    let root = parse_snbt_compound(snbt).expect("test SNBT parses");
    let mut bytes = Vec::new();
    Nbt::Some(BaseNbt::new("", root)).write(&mut bytes);
    bytes
}

const OVERWORLD_MAP: &str =
    r#"dimension:"minecraft:overworld",xCenter:64,zCenter:64,colors:[B;1b]"#;

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("copy target");
    for entry in fs::read_dir(from).expect("fixture dir") {
        let entry = entry.expect("fixture entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy fixture");
        }
    }
}

fn load(worlds: &Worlds, id: i32) -> PersistentMapData {
    worlds
        .steel_files()
        .load_map(MapId::new(id))
        .expect("Steel map reads")
        .expect("Steel map exists")
}

/// `tests/fixtures/vanilla_26_3` was saved by vanilla 26.3's own `SavedDataStorage`
/// from map 7 below, with colors `(i * 7) % 248 - 124` on rows not divisible by 3.
#[tokio::test]
async fn a_real_vanilla_map_round_trips_into_steel() {
    let worlds = Worlds::new("real");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vanilla_26_3"),
        &worlds.vanilla(),
    );

    let report = worlds.convert().await;
    assert_eq!(report.layout, VanillaLayout::Namespaced);
    assert_eq!(
        report.imported.iter().map(|map| map.id).collect::<Vec<_>>(),
        [7]
    );
    assert!(
        report.imported[0].notes.is_empty(),
        "{:?}",
        report.imported[0].notes
    );
    assert_eq!((report.previous_last_id, report.last_id), (-1, 7));

    let map = MapItemSavedData::from_persistent(load(&worlds, 7), true).expect("Steel loads it");
    let expected_colors = (0..MAP_COLOR_COUNT)
        .map(|index| {
            if (index / 128) % 3 == 0 {
                0
            } else {
                (((index * 7) % 248) as i32 - 124) as u8
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(map.colors(), expected_colors);
    assert_eq!(map.dimension().to_string(), "minecraft:the_nether");
    assert_eq!(
        (map.center_x(), map.center_z(), map.scale()),
        (-320, 192, 1)
    );
    assert!(map.is_locked() && map.tracking_position() && !map.unlimited_tracking());
    let banners = map
        .get_banners()
        .map(|banner| (banner.pos().x(), banner.color(), banner.name().cloned()))
        .collect::<Vec<_>>();
    assert_eq!(banners.len(), 2);
    assert!(banners.contains(&(-310, DyeColor::Red, None)));
    let bold_base = PersistentMapBanner::decode_name(&PersistentMapBanner::encode_name(
        &TextComponent::from_nbt(&parse_snbt(r#"{text:"Base",bold:1b}"#).expect("SNBT"))
            .expect("component"),
    ));
    assert!(banners.contains(&(-300, DyeColor::Lime, bold_base)));
    let mut markers = map
        .get_decorations()
        .map(|(key, _)| key.to_owned())
        .collect::<Vec<_>>();
    markers.sort();
    assert_eq!(
        markers,
        ["banner--300,70,200", "banner--310,64,180", "frame-41"]
    );
}

#[tokio::test]
async fn legacy_maps_are_upgraded_before_import() {
    let worlds = Worlds::new("legacy");
    worlds.write_vanilla(
        "data/map_3.dat",
        r#"{data:{dimension:-1b,scale:2b,width:128s,height:128s,xCenter:0,zCenter:256,colors:[B;1b],
        banners:[{Pos:{X:1,Y:64,Z:2},Color:"blue",Name:'{"text":"Gate","italic":"true"}'}],
        frames:[{Pos:{X:5,Y:64,Z:6},Rotation:180,EntityId:9}]}}"#,
    );
    worlds.write_vanilla_bytes("data/idcounts.dat", &plain_nbt("{map:9s}"));

    let report = worlds.convert().await;
    assert_eq!(report.layout, VanillaLayout::Legacy);
    assert_eq!(
        report.last_id, 9,
        "idcounts.dat from before MapIdFix is read"
    );
    let data = load(&worlds, 3);
    assert_eq!(data.dimension, "minecraft:the_nether");
    assert_eq!((data.x_center, data.z_center, data.scale), (0, 256, 2));
    assert_eq!(data.banners.len(), 1);
    assert_eq!(
        (data.banners[0].pos, data.banners[0].color.as_str()),
        ([1, 64, 2], "blue")
    );
    let name = data.banners[0]
        .name
        .as_deref()
        .and_then(PersistentMapBanner::decode_name)
        .expect("the JSON name is unflattened");
    assert_eq!(
        name.to_codec_nbt(),
        parse_snbt(r#"{text:"Gate",italic:1b}"#).expect("SNBT")
    );
    assert_eq!(
        (
            data.frames[0].pos,
            data.frames[0].rotation,
            data.frames[0].entity_id
        ),
        ([5, 64, 6], 180, 9)
    );
}

#[tokio::test]
async fn existing_steel_maps_are_never_overwritten() {
    let worlds = Worlds::new("existing");
    let steel_map = PersistentMapData {
        dimension: "minecraft:the_end".to_owned(),
        x_center: 1,
        z_center: 2,
        scale: 3,
        colors: vec![9; MAP_COLOR_COUNT],
        tracking_position: false,
        unlimited_tracking: false,
        locked: false,
        banners: Vec::new(),
        frames: Vec::new(),
    };
    worlds
        .steel_files()
        .save_map(MapId::new(1), &steel_map)
        .await
        .expect("Steel map saves");
    fs::write(worlds.steel().join("data/maps/2.bin"), b"corrupt").expect("corrupt Steel map");
    for id in 0..3 {
        worlds.write_26_3_map(id, OVERWORLD_MAP);
    }

    let report = worlds.convert().await;
    assert_eq!(
        report.imported.iter().map(|map| map.id).collect::<Vec<_>>(),
        [0]
    );
    assert_eq!(
        report.skipped.iter().map(|map| map.id).collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(report.skipped[0].unreadable.is_none());
    assert!(report.skipped[1].unreadable.is_some());
    assert_eq!(load(&worlds, 1), steel_map);
    assert_eq!(
        fs::read(worlds.steel().join("data/maps/2.bin")).expect("still there"),
        b"corrupt"
    );
}

#[tokio::test]
async fn the_counter_is_raised_to_the_largest_known_id() {
    let worlds = Worlds::new("counter-steel");
    worlds
        .steel_files()
        .save_index(&MapIndex::new(20))
        .await
        .expect("index saves");
    worlds.write_26_3_map(5, OVERWORLD_MAP);
    worlds.write_vanilla(
        "data/minecraft/maps/last_id.dat",
        "{DataVersion:5023,data:{map:6}}",
    );
    let report = worlds.convert().await;
    assert_eq!((report.previous_last_id, report.last_id), (20, 20));
    assert_eq!(
        worlds.steel_files().load_index().await.expect("index"),
        MapIndex::new(20)
    );

    let worlds = Worlds::new("counter-vanilla");
    worlds
        .steel_files()
        .save_index(&MapIndex::new(2))
        .await
        .expect("index saves");
    worlds.write_26_3_map(1, OVERWORLD_MAP);
    worlds.write_vanilla(
        "data/minecraft/maps/last_id.dat",
        "{DataVersion:5023,data:{map:30}}",
    );
    assert_eq!(worlds.convert().await.last_id, 30);
    assert_eq!(
        worlds.steel_files().load_index().await.expect("index"),
        MapIndex::new(30)
    );

    let worlds = Worlds::new("counter-map");
    worlds.write_26_3_map(40, OVERWORLD_MAP);
    worlds.write_vanilla(
        "data/minecraft/maps/last_id.dat",
        "{DataVersion:5023,data:{map:1}}",
    );
    assert_eq!(worlds.convert().await.last_id, 40);
    assert_eq!(
        worlds.steel_files().load_index().await.expect("index"),
        MapIndex::new(40)
    );
}

#[tokio::test]
async fn a_dry_run_writes_nothing() {
    let worlds = Worlds::new("dry-run");
    worlds.write_26_3_map(4, OVERWORLD_MAP);
    let options = ConvertOptions {
        dry_run: true,
        ..worlds.options()
    };
    let report = convert(&options).await.expect("dry run runs");
    assert!(report.dry_run);
    assert_eq!(
        report.imported.iter().map(|map| map.id).collect::<Vec<_>>(),
        [4]
    );
    assert_eq!(report.last_id, 4);
    assert!(!worlds.steel().join("data").exists());
}

#[tokio::test]
async fn dimensions_can_be_remapped_to_another_domain() {
    let worlds = Worlds::new("remap");
    worlds.write_26_3_map(0, OVERWORLD_MAP);
    worlds.write_26_3_map(
        1,
        r#"dimension:"the_nether",xCenter:0,zCenter:0,colors:[B;]"#,
    );
    worlds.write_26_3_map(
        2,
        r#"dimension:"minecraft:the_end",xCenter:0,zCenter:0,colors:[B;]"#,
    );
    let options = ConvertOptions {
        dimension_remap: DimensionRemap::parse([
            "overworld=survival:overworld",
            "minecraft:the_nether=survival:nether",
        ])
        .expect("valid mappings"),
        ..worlds.options()
    };
    convert(&options).await.expect("conversion runs");
    assert_eq!(load(&worlds, 0).dimension, "survival:overworld");
    assert_eq!(load(&worlds, 1).dimension, "survival:nether");
    assert_eq!(
        load(&worlds, 2).dimension,
        "minecraft:the_end",
        "unmapped keys stay"
    );

    assert!(DimensionRemap::parse(["minecraft:overworld"]).is_err());
    assert!(DimensionRemap::parse(["Bad Name=survival:overworld"]).is_err());
    assert!(DimensionRemap::parse(["overworld=a:b", "minecraft:overworld=c:d"]).is_err());
}

#[tokio::test]
async fn broken_maps_are_reported_while_the_rest_import() {
    let worlds = Worlds::new("broken");
    worlds.write_26_3_map(0, OVERWORLD_MAP);
    worlds.write_vanilla_bytes("data/minecraft/maps/1.dat", b"not nbt at all");
    worlds.write_vanilla("data/minecraft/maps/2.dat", "{DataVersion:9999,data:{}}");
    worlds.write_26_3_map(
        3,
        r#"dimension:"minecraft:overworld",zCenter:0,colors:[B;]"#,
    );
    worlds.write_vanilla(
        "data/minecraft/maps/4.dat",
        r#"{DataVersion:4292,data:{dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[B;],
        banners:[{pos:[I;0,0,0],name:{text:"a",hover_event:{action:"show_item",id:"minecraft:chain"}}}]}}"#,
    );
    worlds.write_vanilla(
        "data/minecraft/maps/5.dat",
        r#"{DataVersion:2600,data:{dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[B;],
        banners:[{Pos:{X:0,Y:0,Z:0},Name:"5"}]}}"#,
    );

    let report = worlds.convert().await;
    assert!(report.has_failures());
    assert_eq!(
        report.imported.iter().map(|map| map.id).collect::<Vec<_>>(),
        [0]
    );
    let failures = report
        .failed
        .iter()
        .map(|map| (map.id, map.reason.clone()))
        .collect::<Vec<_>>();
    assert!(matches!(failures[0], (1, MapFailure::InvalidFile(_))));
    assert_eq!(failures[1], (2, MapFailure::NewerDataVersion(9999)));
    assert!(matches!(failures[2], (3, MapFailure::RejectedByVanilla(_))));
    assert!(matches!(failures[3], (4, MapFailure::Unsupported(_))));
    assert!(matches!(failures[4], (5, MapFailure::RejectedByVanilla(_))));
    assert_eq!(report.last_id, 5, "failed ids stay reserved");
}

#[tokio::test]
async fn an_unreadable_vanilla_counter_is_a_warning() {
    let worlds = Worlds::new("bad-counter");
    worlds.write_26_3_map(2, OVERWORLD_MAP);
    worlds.write_vanilla(
        "data/minecraft/maps/last_id.dat",
        r#"{DataVersion:5023,data:{map:"x"}}"#,
    );
    let report = worlds.convert().await;
    assert!(!report.has_failures());
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert_eq!(report.last_id, 2);
}

#[tokio::test]
async fn paths_are_checked_before_anything_is_written() {
    let worlds = Worlds::new("paths");
    worlds.write_26_3_map(0, OVERWORLD_MAP);
    fs::remove_file(worlds.steel().join("level.toml")).expect("remove level.toml");
    assert!(matches!(
        convert(&worlds.options()).await,
        Err(ConvertError::NotASteelWorld(_))
    ));

    let worlds = Worlds::new("no-maps");
    assert!(matches!(
        convert(&worlds.options()).await,
        Err(ConvertError::NoVanillaMaps(_))
    ));

    let worlds = Worlds::new("both-layouts");
    worlds.write_26_3_map(0, OVERWORLD_MAP);
    worlds.write_vanilla("data/map_1.dat", &format!("{{data:{{{OVERWORLD_MAP}}}}}"));
    assert!(matches!(
        convert(&worlds.options()).await,
        Err(ConvertError::BothLayouts(_))
    ));
    assert!(!worlds.steel().join("data").exists());
}
