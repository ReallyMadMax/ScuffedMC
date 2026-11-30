//! Player markers and markers from the `map_decorations` component.

use std::collections::BTreeMap;

use glam::DVec3;
use steel_registry::data_components::components::{MapDecorationEntry, MapDecorations, MapId};
use steel_registry::data_components::vanilla_components::{MAP_DECORATIONS, MAP_ID};
use steel_registry::item_stack::ItemStack;
use steel_registry::map_decoration_type::MapDecorationTypeRef;
use steel_registry::{
    RegistryReference, vanilla_dimension_types, vanilla_items, vanilla_map_decoration_types,
};

use steel_utils::ChunkPos;

use super::{init, loaded_world, new_map, player_at};
use crate::entity::Entity as _;
use crate::entity::RemovalReason;
use crate::inventory::container::Container as _;
use crate::map::{MapDecoration, MapItemSavedData};
use crate::player::Player;
use crate::test_support::{
    advance_test_game_time_to, fresh_test_world_with_dimension_type, insert_ready_full_chunk,
};
use crate::world::World;

/// Inventory slot of the head armor piece.
const HEAD_SLOT: usize = 39;

fn holding(player: &Player, stack: &ItemStack) {
    player.inventory.lock().set_item(0, stack.clone());
}

fn decoration(data: &MapItemSavedData, key: &str) -> Option<MapDecoration> {
    data.get_decorations()
        .find(|(found, _)| *found == key)
        .map(|(_, decoration)| decoration.clone())
}

fn assert_marker(
    data: &MapItemSavedData,
    key: &str,
    decoration_type: MapDecorationTypeRef,
    position: (i8, i8, i8),
) {
    let marker = decoration(data, key).unwrap_or_else(|| panic!("{key} should have a marker"));
    assert_eq!(
        marker.decoration_type().key,
        decoration_type.key,
        "{key} type"
    );
    assert_eq!(
        (marker.x(), marker.y(), marker.rot()),
        position,
        "{key} position"
    );
}

/// A map of `world` (not stored) and a filled map item showing it as map 0.
fn standalone_map(world: &World, origin_x: f64, unlimited: bool) -> (MapItemSavedData, ItemStack) {
    let data =
        MapItemSavedData::create_fresh(origin_x, 0.0, 0, true, unlimited, world.key.clone(), false);
    let mut stack = ItemStack::new(&vanilla_items::FILLED_MAP);
    stack.set(MAP_ID, MapId::new(0));
    (data, stack)
}

#[test]
fn carried_maps_mark_their_holders_in_half_pixels() {
    let fixture = loaded_world("map_player_marker", 2);
    let world = &fixture.world;
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let (east, _) = player_at(world, "East", DVec3::new(10.5, 64.0, -20.5));
    let (west, _) = player_at(world, "West", DVec3::new(-3.5, 64.0, 2.5));
    east.set_rotation((90.0, 0.0));
    west.set_rotation((-90.0, 0.0));
    holding(&east, &stack);
    holding(&west, &stack);

    let mut data = data.lock();
    data.tick_carried_by(&east, &stack, None);
    data.tick_carried_by(&west, &stack, None);

    assert_marker(
        &data,
        "East",
        &vanilla_map_decoration_types::PLAYER,
        (21, -40, 4),
    );
    assert_marker(
        &data,
        "West",
        &vanilla_map_decoration_types::PLAYER,
        (-6, 5, 12),
    );
    assert!(data.is_tracked_count_over_limit(1));
    assert!(!data.is_tracked_count_over_limit(2));
}

#[test]
fn players_beyond_the_edge_are_pinned_there_or_dropped() {
    let fixture = loaded_world("map_off_map_markers", 0);
    let world = &fixture.world;
    let (player, _) = player_at(world, "Far", DVec3::new(0.5, 64.0, 0.5));

    // A map centered 128 blocks west puts the player 128 pixels off its east edge.
    let (mut near, stack) = standalone_map(world, -128.0, false);
    holding(&player, &stack);
    near.tick_carried_by(&player, &stack, None);
    assert_marker(
        &near,
        "Far",
        &vanilla_map_decoration_types::PLAYER_OFF_MAP,
        (127, 1, 0),
    );

    // 384 pixels away is past vanilla's 320-pixel limit.
    let (mut limited, stack) = standalone_map(world, -400.0, false);
    limited.tick_carried_by(&player, &stack, None);
    assert!(decoration(&limited, "Far").is_none());

    let (mut unlimited, stack) = standalone_map(world, -400.0, true);
    unlimited.tick_carried_by(&player, &stack, None);
    assert_marker(
        &unlimited,
        "Far",
        &vanilla_map_decoration_types::PLAYER_OFF_LIMITS,
        (127, 1, 0),
    );
}

#[test]
fn holders_in_other_worlds_or_on_untracked_maps_get_no_marker() {
    let fixture = loaded_world("map_marker_home", 0);
    let other = loaded_world("map_marker_away", 0);
    let (traveler, _) = player_at(&other.world, "Traveler", DVec3::new(0.5, 64.0, 0.5));
    let (mut data, stack) = standalone_map(&fixture.world, 0.0, false);
    holding(&traveler, &stack);

    data.tick_carried_by(&traveler, &stack, None);
    assert!(decoration(&data, "Traveler").is_none());
    assert!(
        data.get_update_packet(MapId::new(0), &traveler).is_some(),
        "the holder still receives the map"
    );

    let (local, _) = player_at(&fixture.world, "Local", DVec3::new(0.5, 64.0, 0.5));
    let mut untracked =
        MapItemSavedData::create_fresh(0.0, 0.0, 0, false, false, fixture.world.key.clone(), false);
    holding(&local, &stack);
    untracked.tick_carried_by(&local, &stack, None);
    assert!(decoration(&untracked, "Local").is_none());
}

#[test]
fn holders_who_drop_the_map_lose_their_marker_and_updates() {
    let fixture = loaded_world("map_marker_drop", 0);
    let world = &fixture.world;
    let (mut data, stack) = standalone_map(world, 0.0, false);
    let (keeper, _) = player_at(world, "Keeper", DVec3::new(0.5, 64.0, 0.5));
    let (dropper, _) = player_at(world, "Dropper", DVec3::new(2.5, 64.0, 0.5));
    holding(&keeper, &stack);
    holding(&dropper, &stack);
    data.tick_carried_by(&dropper, &stack, None);
    data.tick_carried_by(&keeper, &stack, None);
    assert!(decoration(&data, "Dropper").is_some());

    let mut other_id = stack.clone();
    other_id.set(MAP_ID, MapId::new(1));
    let mut other_item = ItemStack::new(&vanilla_items::OCEAN_MONUMENT_MAP);
    other_item.set(MAP_ID, MapId::new(0));
    {
        let mut inventory = dropper.inventory.lock();
        inventory.set_item(0, other_item);
        inventory.set_item(1, other_id);
    }
    data.tick_carried_by(&keeper, &stack, None);

    assert!(decoration(&data, "Dropper").is_none());
    assert!(decoration(&data, "Keeper").is_some());
    assert!(
        data.get_update_packet(MapId::new(0), &dropper).is_none(),
        "neither another map id nor another map item counts"
    );
}

#[test]
fn removed_holders_lose_their_marker_and_updates() {
    let fixture = loaded_world("map_marker_removed", 0);
    let world = &fixture.world;
    let (mut data, stack) = standalone_map(world, 0.0, false);
    let (keeper, _) = player_at(world, "Keeper", DVec3::new(0.5, 64.0, 0.5));
    let (leaver, _) = player_at(world, "Leaver", DVec3::new(2.5, 64.0, 0.5));
    holding(&keeper, &stack);
    holding(&leaver, &stack);
    data.tick_carried_by(&leaver, &stack, None);
    assert!(decoration(&data, "Leaver").is_some());

    leaver.set_removed(RemovalReason::Discarded);
    data.tick_carried_by(&keeper, &stack, None);

    assert!(decoration(&data, "Leaver").is_none());
    assert!(data.get_update_packet(MapId::new(0), &leaver).is_none());
}

#[test]
fn map_invisibility_equipment_hides_a_marker_from_other_holders() {
    let fixture = loaded_world("map_marker_pumpkin", 0);
    let world = &fixture.world;
    let (mut data, stack) = standalone_map(world, 0.0, false);
    let (hidden, _) = player_at(world, "Hidden", DVec3::new(0.5, 64.0, 0.5));
    let (seeker, _) = player_at(world, "Seeker", DVec3::new(4.5, 64.0, 0.5));
    holding(&hidden, &stack);
    holding(&seeker, &stack);
    hidden
        .inventory
        .lock()
        .set_item(HEAD_SLOT, ItemStack::new(&vanilla_items::CARVED_PUMPKIN));

    data.tick_carried_by(&hidden, &stack, None);
    assert!(
        decoration(&data, "Hidden").is_some(),
        "players still see themselves"
    );
    data.tick_carried_by(&seeker, &stack, None);

    assert!(decoration(&data, "Hidden").is_none());
    assert!(decoration(&data, "Seeker").is_some());
}

#[test]
fn component_decorations_are_added_once_and_follow_the_map_bounds() {
    init();
    let fixture = loaded_world("map_component_markers", 0);
    let world = &fixture.world;
    let (mut data, mut stack) = standalone_map(world, 0.0, false);
    let entry = |decoration_type, x, z| {
        MapDecorationEntry::new(RegistryReference::new(decoration_type), x, z, 180.0)
    };
    stack.set(
        MAP_DECORATIONS,
        MapDecorations::new(BTreeMap::from([
            (
                "+".to_owned(),
                entry(&vanilla_map_decoration_types::TARGET_X, 10.0, 20.0),
            ),
            (
                "far".to_owned(),
                entry(&vanilla_map_decoration_types::RED_X, 500.0, 0.0),
            ),
        ])),
    );
    let (player, _) = player_at(world, "Reader", DVec3::new(0.5, 64.0, 0.5));
    holding(&player, &stack);

    data.tick_carried_by(&player, &stack, None);

    assert_marker(
        &data,
        "+",
        &vanilla_map_decoration_types::TARGET_X,
        (20, 40, 8),
    );
    assert!(
        decoration(&data, "far").is_none(),
        "markers off a limited map are dropped"
    );
    assert!(
        !data.is_tracked_count_over_limit(1),
        "target markers are not counted"
    );

    let (mut unlimited, _) = standalone_map(world, 0.0, true);
    unlimited.tick_carried_by(&player, &stack, None);
    assert_marker(
        &unlimited,
        "far",
        &vanilla_map_decoration_types::RED_X,
        (127, 0, 8),
    );
}

#[test]
fn nether_markers_spin_with_the_game_time() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "minecraft",
        "map_nether_spin",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    advance_test_game_time_to(world, 5000);
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let (player, _) = player_at(world, "Lost", DVec3::new(0.5, 64.0, 0.5));
    player.set_rotation((90.0, 0.0));
    holding(&player, &stack);

    let mut data = data.lock();
    data.tick_carried_by(&player, &stack, None);

    assert_marker(
        &data,
        "Lost",
        &vanilla_map_decoration_types::PLAYER,
        (1, 1, 11),
    );
}
