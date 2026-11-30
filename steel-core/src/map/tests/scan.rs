//! The terrain scan that paints held maps.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, SlabType};
use steel_registry::data_components::vanilla_components::MAP_ID;
use steel_registry::map_color::{MapColor, MapColorBrightness};
use steel_registry::{vanilla_blocks, vanilla_dimension_types};
use steel_utils::{BlockPos, ChunkPos};

use super::{FLOOR_Y, floor_chunk, loaded_world, new_map, player_at, set};
use crate::behavior::InventoryTickContext;
use crate::behavior::items::MapItem;
use crate::inventory::container::Container as _;
use crate::map::{HALF_MAP_SIZE, MAP_SIZE, MapItemSavedData};
use crate::player::Player;
use crate::test_support::{
    TestWorld, fresh_test_world_with_dimension_type, insert_ready_full_chunk,
};
use crate::world::World;

/// Updates needed for the phased scan to visit every column once.
const FULL_SCAN_UPDATES: usize = 16;

fn paint(world: &World, player: &Arc<Player>, data: &mut MapItemSavedData) {
    for _ in 0..FULL_SCAN_UPDATES {
        MapItem::update(world, player, data);
    }
}

/// The color of the pixel over block (`x`, `z`) of a scale-0 map centered on (0, 0).
fn pixel(data: &MapItemSavedData, x: i32, z: i32) -> u8 {
    data.colors()[((x + HALF_MAP_SIZE) + (z + HALF_MAP_SIZE) * MAP_SIZE) as usize]
}

fn packed(color: MapColor, brightness: MapColorBrightness) -> u8 {
    color.get_packed_id(brightness)
}

/// A stone-floored chunk (0, 0) with a player standing at its corner.
fn floored(key: &'static str) -> (TestWorld, Arc<Player>) {
    let fixture = loaded_world(key, 0);
    floor_chunk(&fixture.world, ChunkPos::new(0, 0));
    let (player, _) = player_at(&fixture.world, "Painter", DVec3::new(0.5, 64.0, 0.5));
    (fixture, player)
}

#[test]
fn surface_blocks_paint_their_map_color_and_slopes_shade() {
    let (fixture, player) = floored("map_scan_surface");
    let world = &fixture.world;
    set(
        world,
        BlockPos::new(2, FLOOR_Y, 3),
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    set(
        world,
        BlockPos::new(4, FLOOR_Y, 5),
        vanilla_blocks::SAND.default_state(),
    );
    set(
        world,
        BlockPos::new(7, FLOOR_Y + 1, 8),
        vanilla_blocks::STONE.default_state(),
    );
    set(
        world,
        BlockPos::new(5, FLOOR_Y + 1, 12),
        vanilla_blocks::GLASS.default_state(),
    );
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();

    paint(world, &player, &mut data);

    assert_eq!(
        pixel(&data, 2, 3),
        packed(MapColor::GRASS, MapColorBrightness::Normal)
    );
    assert_eq!(
        pixel(&data, 4, 5),
        packed(MapColor::SAND, MapColorBrightness::Normal)
    );
    assert_eq!(
        pixel(&data, 7, 8),
        packed(MapColor::STONE, MapColorBrightness::High),
        "a step up is lit"
    );
    assert_eq!(
        pixel(&data, 7, 9),
        packed(MapColor::STONE, MapColorBrightness::Low),
        "a step down is shaded"
    );
    assert_eq!(
        pixel(&data, 5, 12),
        packed(MapColor::STONE, MapColorBrightness::Normal),
        "blocks without a map color are looked through"
    );
    assert_eq!(
        pixel(&data, -1, 3),
        0,
        "pixels over unloaded chunks stay blank"
    );
}

#[test]
fn water_is_shaded_by_its_depth() {
    let (fixture, player) = floored("map_scan_water");
    let world = &fixture.world;
    let water = vanilla_blocks::WATER.default_state();
    // (block x, depth): the checkerboard adds shade at odd x.
    for (x, depth) in [(2, 1), (3, 6), (4, 10), (5, 4), (6, 5), (8, 9)] {
        for y in FLOOR_Y - depth + 1..=FLOOR_Y {
            set(world, BlockPos::new(x, y, 10), water);
        }
        set(
            world,
            BlockPos::new(x, FLOOR_Y - depth, 10),
            vanilla_blocks::STONE.default_state(),
        );
    }
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();

    paint(world, &player, &mut data);

    let brightness = |x| pixel(&data, x, 10);
    assert_eq!(
        brightness(2),
        packed(MapColor::WATER, MapColorBrightness::High)
    );
    assert_eq!(
        brightness(3),
        packed(MapColor::WATER, MapColorBrightness::Normal)
    );
    assert_eq!(
        brightness(4),
        packed(MapColor::WATER, MapColorBrightness::Low)
    );
    assert_eq!(
        brightness(5),
        packed(MapColor::WATER, MapColorBrightness::Normal),
        "the checkerboard darkens shallow water"
    );
    assert_eq!(
        brightness(6),
        packed(MapColor::WATER, MapColorBrightness::Normal),
        "half shade is no longer bright"
    );
    assert_eq!(
        brightness(8),
        packed(MapColor::WATER, MapColorBrightness::Normal),
        "nine tenths shade is not yet dark"
    );
}

#[test]
fn waterlogged_blocks_show_water_unless_their_top_is_sturdy() {
    let (fixture, player) = floored("map_scan_waterlogged");
    let world = &fixture.world;
    let slab = vanilla_blocks::SMOOTH_STONE_SLAB
        .default_state()
        .set_value(&BlockStateProperties::WATERLOGGED, true);
    set(
        world,
        BlockPos::new(2, FLOOR_Y, 12),
        slab.set_value(&BlockStateProperties::SLAB_TYPE, SlabType::Bottom),
    );
    set(
        world,
        BlockPos::new(3, FLOOR_Y, 12),
        slab.set_value(&BlockStateProperties::SLAB_TYPE, SlabType::Top),
    );
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();

    paint(world, &player, &mut data);

    assert_eq!(
        pixel(&data, 2, 12),
        packed(MapColor::WATER, MapColorBrightness::High)
    );
    assert_eq!(
        pixel(&data, 3, 12),
        packed(MapColor::STONE, MapColorBrightness::Normal)
    );
}

#[test]
fn fresh_maps_snap_to_the_zoom_grid() {
    let dimension = steel_utils::Identifier::vanilla_static("overworld");
    let center = |x, z, scale| {
        let data =
            MapItemSavedData::create_fresh(x, z, scale, true, false, dimension.clone(), false);
        (data.center_x(), data.center_z())
    };

    assert_eq!(center(0.0, 0.0, 0), (0, 0));
    assert_eq!(center(64.0, -65.0, 0), (128, -128));
    assert_eq!(center(0.0, 0.0, 1), (64, 64));
    assert_eq!(center(-1.0, 2000.0, 4), (960, 3008));

    let scaled = MapItemSavedData::create_fresh(-100.0, 0.0, 3, true, true, dimension, false);
    let once = scaled.scaled();
    assert_eq!(
        (once.scale(), once.center_x(), once.center_z()),
        (4, -1088, 960)
    );
    assert!(
        once.unlimited_tracking(),
        "a scaled copy keeps its tracking"
    );
    assert_eq!(once.scaled().scale(), 4, "the zoom stops at the maximum");
}

#[test]
fn zoomed_pixels_take_the_most_common_color_and_the_first_on_ties() {
    let fixture = loaded_world("map_scan_zoomed", 0);
    let world = &fixture.world;
    floor_chunk(world, ChunkPos::new(0, 0));
    let sand = vanilla_blocks::SAND.default_state();
    let grass = vanilla_blocks::GRASS_BLOCK.default_state();
    // The pixel over blocks 0..2 is scanned (0,0), (0,1), (1,0), (1,1).
    for (x, z, state) in [(0, 0, sand), (0, 1, grass), (1, 0, grass), (1, 1, sand)] {
        set(world, BlockPos::new(x, FLOOR_Y, z), state);
    }
    for (x, z, state) in [(2, 2, sand), (2, 3, grass), (3, 2, grass), (3, 3, grass)] {
        set(world, BlockPos::new(x, FLOOR_Y, z), state);
    }
    // A raised area over blocks 4..6 x 8..10, and water two deep over 8..10 x 8..10.
    let stone = vanilla_blocks::STONE.default_state();
    let water = vanilla_blocks::WATER.default_state();
    for (dx, dz) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        set(world, BlockPos::new(4 + dx, FLOOR_Y + 1, 8 + dz), stone);
        set(world, BlockPos::new(8 + dx, FLOOR_Y, 8 + dz), water);
        set(world, BlockPos::new(8 + dx, FLOOR_Y - 1, 8 + dz), water);
    }
    // Three of the four blocks over 6..8 x 8..10 are raised, averaging a 0.75 step.
    for (dx, dz) in [(0, 0), (0, 1), (1, 0)] {
        set(world, BlockPos::new(6 + dx, FLOOR_Y + 1, 8 + dz), stone);
    }
    let (_, data, _) = new_map(world, 0, 0, 1);
    let (player, _) = player_at(world, "Zoomer", DVec3::new(0.5, 64.0, 0.5));
    let mut data = data.lock();
    assert_eq!((data.center_x(), data.center_z()), (64, 64));

    paint(world, &player, &mut data);

    let color_at = |img_x: i32, img_y: i32| data.colors()[(img_x + img_y * MAP_SIZE) as usize] >> 2;
    assert_eq!(
        color_at(32, 32),
        MapColor::SAND.id,
        "ties keep the first color"
    );
    assert_eq!(color_at(33, 33), MapColor::GRASS.id);
    let packed_at = |img_x: i32, img_y: i32| data.colors()[(img_x + img_y * MAP_SIZE) as usize];
    assert_eq!(
        packed_at(34, 36),
        packed(MapColor::STONE, MapColorBrightness::Normal),
        "heights are averaged over the area and the slope is scaled down"
    );
    assert_eq!(
        packed_at(35, 36),
        packed(MapColor::STONE, MapColorBrightness::High),
        "a 0.7 slope is past the 0.6 threshold"
    );
    assert_eq!(
        packed_at(35, 37),
        packed(MapColor::STONE, MapColorBrightness::Low)
    );
    assert_eq!(
        packed_at(36, 36),
        packed(MapColor::WATER, MapColorBrightness::High),
        "water depth is averaged over the area"
    );
}

#[test]
fn a_changed_column_keeps_the_scan_going_into_the_next() {
    let (fixture, player) = floored("map_scan_consecutive");
    let world = &fixture.world;
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();

    MapItem::update(world, &player, &mut data);

    assert_eq!(pixel(&data, 0, 3), 0, "column 0 is not this update's phase");
    assert_ne!(pixel(&data, 1, 3), 0, "column 1 is this update's phase");
    assert_ne!(
        pixel(&data, 8, 3),
        0,
        "columns after a changed one are scanned too"
    );
}

#[test]
fn only_unlocked_maps_held_in_a_hand_and_in_their_own_world_update() {
    let (fixture, player) = floored("map_scan_held");
    let world = &fixture.world;
    let (_, held, stack) = new_map(world, 0, 0, 0);
    let (locked_id, ..) = new_map(world, 0, 0, 0);
    let storage = world.map_data_storage().expect("map storage");
    let locked = storage.set(locked_id, held.lock().locked());
    let mut locked_stack = stack.clone();
    locked_stack.set(MAP_ID, locked_id);
    let (pocket_id, pocket, _) = new_map(world, 0, 0, 0);
    let mut pocket_stack = stack.clone();
    pocket_stack.set(MAP_ID, pocket_id);
    let (archivist, _) = player_at(world, "Archivist", DVec3::new(0.5, 64.0, 0.5));
    {
        let mut inventory = player.inventory.lock();
        inventory.set_item(0, stack);
        inventory.set_item(5, pocket_stack);
    }
    archivist.inventory.lock().set_item(0, locked_stack);

    for _ in 0..FULL_SCAN_UPDATES {
        InventoryTickContext::tick_player_inventory(world, &player);
        InventoryTickContext::tick_player_inventory(world, &archivist);
    }

    let painted = |data: &MapItemSavedData| data.colors().iter().any(|&color| color != 0);
    assert!(painted(&held.lock()), "the selected map is painted");
    assert!(!painted(&locked.lock()), "a locked map keeps its colors");
    assert!(
        !painted(&pocket.lock()),
        "maps outside the hands are not painted"
    );

    let away = loaded_world("map_scan_elsewhere", 0);
    let (visitor, _) = player_at(&away.world, "Visitor", DVec3::new(0.5, 64.0, 0.5));
    let (_, foreign, _) = new_map(world, 0, 0, 0);
    let mut foreign = foreign.lock();
    paint(&away.world, &visitor, &mut foreign);
    assert!(!painted(&foreign), "a map only paints its own world");
}

#[test]
fn ceiling_worlds_paint_noise_within_half_the_radius() {
    super::init();
    let fixture = fresh_test_world_with_dimension_type(
        "minecraft",
        "map_scan_nether",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    insert_ready_full_chunk(world, ChunkPos::new(0, -4));
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();
    let (near, _) = player_at(world, "Near", DVec3::new(0.5, 64.0, 0.5));

    paint(world, &near, &mut data);

    assert_eq!(
        pixel(&data, 2, 7),
        packed(MapColor::DIRT, MapColorBrightness::Normal)
    );
    assert_eq!(
        pixel(&data, 5, 3),
        packed(MapColor::STONE, MapColorBrightness::Normal)
    );

    let (_, far_data, _) = new_map(world, 0, 0, 0);
    let mut far_data = far_data.lock();
    let (far, _) = player_at(world, "Far", DVec3::new(0.5, 64.0, -60.5));
    paint(world, &far, &mut far_data);
    assert_eq!(
        pixel(&far_data, 2, 7),
        0,
        "68 pixels away is past the halved radius"
    );
    assert_ne!(pixel(&far_data, 2, -60), 0);
    assert_eq!(
        pixel(&far_data, 0, 2),
        0,
        "the rim of the radius is dithered"
    );
    assert_ne!(pixel(&far_data, 1, 2), 0);
}

#[test]
fn surface_detection_ignores_empty_columns_down_to_bedrock() {
    let fixture = loaded_world("map_scan_void", 0);
    let world = &fixture.world;
    let (player, _) = player_at(world, "Void", DVec3::new(0.5, 64.0, 0.5));
    let (_, data, _) = new_map(world, 0, 0, 0);
    let mut data = data.lock();

    paint(world, &player, &mut data);

    assert_eq!(
        pixel(&data, 3, 3) >> 2,
        vanilla_blocks::BEDROCK.default_state().get_map_color().id,
        "an empty column shows bedrock"
    );
}
