//! Map ids, persistence and domain isolation.

use std::env::temp_dir;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rustc_hash::FxHashMap;
use steel_registry::data_components::components::MapId;
use steel_registry::dimension_type::DimensionTypeRef;
use steel_registry::{DyeColor, vanilla_dimension_types, vanilla_map_decoration_types};
use steel_utils::{BlockPos, Identifier};
use text_components::TextComponent;
use tokio::runtime::Builder;

use super::{init, loaded_world, new_map};
use crate::map::storage::{MapFiles, MapIndex, PersistentMapBanner, PersistentMapFrame};
use crate::map::{DomainMaps, MapDataStorage, MapItemSavedData};
use crate::test_support::test_domain;

fn temp_world(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after Unix epoch")
        .as_nanos();
    temp_dir().join(format!("steel-maps-{name}-{unique}"))
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime should start")
        .block_on(future)
}

fn overworld_types() -> FxHashMap<Identifier, DimensionTypeRef> {
    FxHashMap::from_iter([
        (
            Identifier::vanilla_static("overworld"),
            &vanilla_dimension_types::OVERWORLD,
        ),
        (
            Identifier::vanilla_static("the_nether"),
            &vanilla_dimension_types::THE_NETHER,
        ),
    ])
}

#[test]
fn map_ids_count_up_from_zero_per_world_storage() {
    let fixture = loaded_world("map_ids", 0);
    let world = &fixture.world;

    let ids = [0, 1, 2].map(|_| new_map(world, 0, 0, 0).0);

    assert_eq!(ids, [MapId::new(0), MapId::new(1), MapId::new(2)]);
}

#[test]
fn saved_maps_round_trip_through_the_domain_files() {
    init();
    let world_dir = temp_world("round-trip");
    let storage = MapDataStorage::new(
        MapFiles::new(Some(&world_dir)),
        MapIndex::default(),
        overworld_types(),
    );
    let id = storage.get_free_map_id();
    let mut data = MapItemSavedData::create_fresh(
        100.0,
        -300.0,
        2,
        true,
        true,
        Identifier::vanilla_static("overworld"),
        false,
    );
    data.set_color(3, 4, 77);
    let mut persistent = data.to_persistent();
    persistent.locked = true;
    persistent.banners.push(PersistentMapBanner {
        pos: [90, 70, -290],
        color: DyeColor::Lime.serialized_name().to_owned(),
        name: Some({
            let mut bytes = Vec::new();
            TextComponent::plain("Camp")
                .to_codec_nbt()
                .write(&mut bytes);
            bytes
        }),
    });
    persistent.frames.push(PersistentMapFrame {
        pos: [95, 64, -295],
        rotation: 180,
        entity_id: 41,
    });
    let data = MapItemSavedData::from_persistent(persistent.clone(), false)
        .expect("the map data is valid");
    storage.set(id, data);

    assert_eq!(block_on(storage.save()).expect("maps save"), 2);
    assert_eq!(
        block_on(storage.save()).expect("nothing changed"),
        0,
        "a save clears the dirty state"
    );

    let reopened = block_on(MapDataStorage::load(
        MapFiles::new(Some(&world_dir)),
        overworld_types(),
    ))
    .expect("the index loads");
    assert_eq!(reopened.get_free_map_id(), MapId::new(1));
    let loaded = reopened.get(id).expect("the saved map loads");
    let loaded = loaded.lock();
    assert_eq!(loaded.to_persistent(), persistent);
    assert!(loaded.is_locked());
    assert_eq!(loaded.colors()[3 + 4 * 128], 77);
    let banner = loaded
        .get_banners()
        .next()
        .expect("the banner marker loads");
    assert_eq!(banner.pos(), BlockPos::new(90, 70, -290));
    assert_eq!(banner.name(), Some(&TextComponent::plain("Camp")));
    let decorations = loaded
        .get_decorations()
        .map(|(key, decoration)| (key.to_owned(), decoration.decoration_type().key.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        decorations,
        vec![
            (
                "banner-90,70,-290".to_owned(),
                vanilla_map_decoration_types::BANNER_LIME.key.clone()
            ),
            (
                "frame-41".to_owned(),
                vanilla_map_decoration_types::FRAME.key.clone()
            ),
        ],
        "loaded markers become decorations"
    );
    assert!(
        reopened.get(MapId::new(9)).is_none(),
        "a missing map stays missing"
    );
    fs::remove_dir_all(world_dir).expect("remove test world");
}

#[test]
fn malformed_saved_maps_load_with_vanilla_defaults() {
    init();
    let mut persistent = MapItemSavedData::create_fresh(
        0.0,
        0.0,
        0,
        true,
        false,
        Identifier::vanilla_static("overworld"),
        false,
    )
    .to_persistent();
    persistent.scale = 9;
    persistent.colors = vec![5; 10];
    persistent.banners.push(PersistentMapBanner {
        pos: [1, 2, 3],
        color: "not_a_color".to_owned(),
        name: Some(vec![0xFF, 0x00]),
    });

    let data = MapItemSavedData::from_persistent(persistent, false).expect("lenient fields load");

    assert_eq!(data.scale(), 4, "the scale is clamped");
    assert!(
        data.colors().iter().all(|&color| color == 0),
        "short colors load blank"
    );
    let banner = data.get_banners().next().expect("the banner still loads");
    assert_eq!(banner.color(), DyeColor::White);
    assert_eq!(banner.name(), None);
}

#[test]
fn nether_maps_are_recognized_from_the_domain_worlds() {
    init();
    let storage = MapDataStorage::new(MapFiles::new(None), MapIndex::default(), overworld_types());

    assert!(storage.is_nether_dimension(&Identifier::vanilla_static("the_nether")));
    assert!(!storage.is_nether_dimension(&Identifier::vanilla_static("overworld")));
    assert!(!storage.is_nether_dimension(&Identifier::vanilla_static("unknown")));
}

#[test]
fn domains_keep_separate_maps_and_ids() {
    init();
    let first = test_domain("maps_first", &["overworld", "nether"]);
    let second = test_domain("maps_second", &["overworld"]);
    let first_maps = block_on(DomainMaps::load(&first)).expect("first domain maps load");
    let _second_maps = block_on(DomainMaps::load(&second)).expect("second domain maps load");
    let first_default = first
        .default_world("maps_first")
        .expect("first default world");
    let first_other = first
        .get(&Identifier::new_static("maps_first", "nether"))
        .expect("second world of the first domain");
    let second_default = second
        .default_world("maps_second")
        .expect("second default world");

    let (first_id, ..) = new_map(first_default, 0, 0, 0);
    let (shared_id, ..) = new_map(first_other, 0, 0, 0);
    let (second_id, ..) = new_map(second_default, 0, 0, 0);

    assert_eq!((first_id, shared_id), (MapId::new(0), MapId::new(1)));
    assert_eq!(second_id, MapId::new(0), "another domain counts on its own");
    assert!(
        first_other.get_map_data(first_id).is_some(),
        "a domain shares its maps"
    );
    let first_center = first_default
        .get_map_data(MapId::new(0))
        .expect("first map")
        .lock()
        .dimension()
        .clone();
    let second_center = second_default
        .get_map_data(MapId::new(0))
        .expect("second map")
        .lock()
        .dimension()
        .clone();
    assert_ne!(first_center, second_center, "same id, different maps");
    assert!(second_default.get_map_data(MapId::new(1)).is_none());

    block_on(first_maps.save()).expect("in-memory saves succeed");
    assert_eq!(block_on(first_maps.save()).expect("nothing changed"), 0);
    assert!(
        first_default.get_map_data(first_id).is_some(),
        "ephemeral worlds keep their maps in memory"
    );
}
