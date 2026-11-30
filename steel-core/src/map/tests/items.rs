//! Empty maps, map updates for holders, crafting post-processing and banner markers.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::RegistryReference;
use steel_registry::data_components::components::{
    MapDecorationEntry, MapDecorations, MapId, MapPostProcessing,
};
use steel_registry::data_components::vanilla_components::{
    CUSTOM_NAME, MAP_DECORATIONS, MAP_ID, MAP_POST_PROCESSING,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{vanilla_blocks, vanilla_items, vanilla_map_decoration_types};
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::{BlockPos, ChunkPos, Direction};
use text_components::TextComponent;

use super::{FLOOR_Y, MapUpdate, floor_chunk, loaded_world, map_updates, new_map, player_at, set};
use crate::behavior::items::{EmptyMapItem, MapItem};
use crate::behavior::{
    BlockHitResult, InteractionResult, ItemBehavior as _, UseItemContext, UseOnContext,
};
use crate::entity::Entity as _;
use crate::inventory::container::Container as _;
use crate::map::storage::PersistentMapBanner;
use crate::map::{MAP_SIZE, MapBanner, MapItemSavedData, TRACKED_DECORATION_LIMIT};
use crate::player::Player;
use crate::test_support::insert_ready_full_chunk;
use crate::world::World;

fn use_empty_map(player: &Arc<Player>, world: &Arc<World>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        world,
        Arc::clone(&player.inventory),
    );
    EmptyMapItem.use_item(&mut context)
}

fn filled_maps(player: &Player) -> Vec<ItemStack> {
    let inventory = player.inventory.lock();
    (0..inventory.get_container_size())
        .map(|slot| inventory.get_item(slot).clone())
        .filter(|stack| stack.is(&vanilla_items::FILLED_MAP))
        .collect()
}

fn maps_used(player: &Player) -> Option<i32> {
    let stat = vanilla_stat_types::ITEM_USED.get(&vanilla_items::MAP);
    player
        .stats()
        .into_iter()
        .find(|(found, _)| *found == stat)
        .map(|(_, count)| count)
}

#[test]
fn using_empty_maps_consumes_one_and_maps_the_grid_cell_underfoot() {
    let fixture = loaded_world("map_empty_use", 0);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(4, -5));
    let (player, _) = player_at(world, "Mapper", DVec3::new(70.5, 64.0, -70.5));
    player
        .inventory
        .lock()
        .set_item(0, ItemStack::with_count(&vanilla_items::MAP, 2));

    assert_eq!(use_empty_map(&player, world), InteractionResult::Success);

    let hand = player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone();
    assert!(hand.is(&vanilla_items::MAP));
    assert_eq!(hand.count(), 1);
    let maps = filled_maps(&player);
    assert_eq!(maps.len(), 1, "the new map goes into the inventory");
    assert_eq!(maps[0].get(MAP_ID), Some(&MapId::new(0)));
    assert_eq!(maps_used(&player), Some(1));
    let data = world
        .get_map_data(MapId::new(0))
        .expect("the map is stored");
    let data = data.lock();
    assert_eq!((data.center_x(), data.center_z()), (128, -128));
    assert_eq!(data.scale(), 0);
    assert!(data.tracking_position() && !data.unlimited_tracking() && !data.is_locked());
    assert_eq!(data.dimension(), &world.key);

    assert_eq!(use_empty_map(&player, world), InteractionResult::Success);
    let hand = player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone();
    assert_eq!(
        hand.get(MAP_ID),
        Some(&MapId::new(1)),
        "the last empty map turns into the filled map"
    );
    assert_eq!(maps_used(&player), Some(2));
}

#[test]
fn the_last_empty_map_turns_into_the_filled_map_in_the_selected_slot() {
    let fixture = loaded_world("map_empty_selected", 0);
    let world = &fixture.world;
    let (player, _) = player_at(world, "Mapper", DVec3::new(0.5, 64.0, 0.5));
    {
        let mut inventory = player.inventory.lock();
        inventory.set_selected_slot(3);
        inventory.set_item(3, ItemStack::new(&vanilla_items::MAP));
    }

    assert_eq!(use_empty_map(&player, world), InteractionResult::Success);

    let inventory = player.inventory.lock();
    assert!(inventory.get_item(3).is(&vanilla_items::FILLED_MAP));
    assert!(inventory.get_item(0).is_empty());
}

#[test]
fn creative_players_keep_their_empty_map() {
    let fixture = loaded_world("map_empty_creative", 0);
    let world = &fixture.world;
    let (player, _) = player_at(world, "Builder", DVec3::new(0.5, 64.0, 0.5));
    player.restore_game_modes(GameType::Creative, None);
    player
        .inventory
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::MAP));

    assert_eq!(use_empty_map(&player, world), InteractionResult::Success);

    let hand = player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone();
    assert!(hand.is(&vanilla_items::MAP));
    assert_eq!(filled_maps(&player).len(), 1);
}

#[test]
fn holders_get_the_whole_map_first_then_only_changed_pixels() {
    let fixture = loaded_world("map_holder_packets", 0);
    let world = &fixture.world;
    floor_chunk(world, ChunkPos::new(0, 0));
    let (id, data, stack) = new_map(world, 0, 0, 0);
    let (player, packets) = player_at(world, "Holder", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack);

    Arc::clone(&player).tick();

    assert_eq!(
        map_updates(&packets),
        vec![MapUpdate {
            map_id: id.id(),
            scale: 0,
            locked: false,
            decoration_count: Some(1),
            patch: Some((0, 0, 128, 128)),
        }]
    );

    let mut data = data.lock();
    assert!(
        data.get_update_packet(id, &player).is_none(),
        "nothing changed since the last update"
    );
    data.clear_dirty();
    data.set_color(5, 6, 9);
    data.set_color(10, 2, 13);
    assert!(data.is_dirty(), "painted pixels must be saved");
    let patch = data
        .get_update_packet(id, &player)
        .and_then(|packet| packet.color_patch)
        .expect("changed pixels are sent");
    assert_eq!(
        (patch.start_x, patch.start_y, patch.width, patch.height),
        (5, 2, 6, 5)
    );
    assert_eq!(patch.map_colors[4 * 6], 9);
    assert_eq!(patch.map_colors[5], 13);
    let other = player_at(world, "Stranger", DVec3::new(0.5, 64.0, 0.5)).0;
    assert!(
        data.get_update_packet(id, &other).is_none(),
        "only holders get updates"
    );
}

#[test]
fn changing_decorations_are_resent_every_fifth_update() {
    let fixture = loaded_world("map_decoration_resend", 0);
    let world = &fixture.world;
    let (id, data, stack) = new_map(world, 0, 0, 0);
    let (player, _) = player_at(world, "Walker", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack.clone());
    let mut data = data.lock();
    data.tick_carried_by(&player, &stack, None);
    assert!(data.get_update_packet(id, &player).is_some());
    data.tick_carried_by(&player, &stack, None);
    assert!(
        data.get_update_packet(id, &player).is_none(),
        "unchanged decorations are not resent"
    );

    let mut sent = Vec::new();
    for step in 1..=6_u8 {
        player.set_rotation((f32::from(step) * 30.0, 0.0));
        data.tick_carried_by(&player, &stack, None);
        sent.push(
            data.get_update_packet(id, &player)
                .is_some_and(|packet| packet.decorations.is_some()),
        );
    }

    assert_eq!(sent, [false, false, false, false, true, false]);
}

#[test]
fn crafting_post_processing_locks_or_zooms_a_copy() {
    let fixture = loaded_world("map_post_processing", 0);
    let world = &fixture.world;
    let (original_id, original, stack) = new_map(world, 0, 0, 0);
    original.lock().set_color(1, 2, 33);
    let banner = BlockPos::new(3, FLOOR_Y + 1, 4);
    place_banner(world, banner, "Kept");
    assert!(original.lock().toggle_banner(world, banner));

    let mut locked_stack = stack.clone();
    locked_stack.set(MAP_POST_PROCESSING, MapPostProcessing::Lock);
    MapItem.on_crafted_post_process(&mut locked_stack, world);
    let locked_id = *locked_stack.get(MAP_ID).expect("a map id");
    assert_ne!(locked_id, original_id);
    assert!(!locked_stack.has(MAP_POST_PROCESSING));
    let locked = world.get_map_data(locked_id).expect("the locked copy");
    let locked = locked.lock();
    assert!(locked.is_locked());
    assert_eq!(locked.colors()[1 + 2 * MAP_SIZE as usize], 33);
    assert_eq!(
        locked.get_banners().map(MapBanner::pos).collect::<Vec<_>>(),
        vec![banner],
        "the locked copy keeps the banner markers"
    );
    assert!(
        locked.is_tracked_count_over_limit(0),
        "and their tracked count"
    );
    assert!(!original.lock().is_locked(), "the original keeps updating");

    let mut zoomed_stack = stack.clone();
    zoomed_stack.set(MAP_POST_PROCESSING, MapPostProcessing::Scale);
    MapItem.on_crafted_post_process(&mut zoomed_stack, world);
    let zoomed = world
        .get_map_data(*zoomed_stack.get(MAP_ID).expect("a map id"))
        .expect("the zoomed copy");
    let zoomed = zoomed.lock();
    assert_eq!(
        (zoomed.scale(), zoomed.center_x(), zoomed.center_z()),
        (1, 64, 64)
    );
    assert!(zoomed.colors().iter().all(|&color| color == 0));
    assert!(!zoomed_stack.has(MAP_POST_PROCESSING));

    let mut plain = stack;
    MapItem.on_crafted_post_process(&mut plain, world);
    assert_eq!(plain.get(MAP_ID), Some(&original_id));
}

/// Places a named lime banner at `pos`.
fn place_banner(world: &Arc<World>, pos: BlockPos, name: &str) {
    set(world, pos, vanilla_blocks::LIME_BANNER.default_state());
    name_banner(world, pos, name);
}

fn name_banner(world: &World, pos: BlockPos, name: &str) {
    let mut item = ItemStack::new(&vanilla_items::LIME_BANNER);
    item.set(CUSTOM_NAME, TextComponent::plain(name.to_owned()));
    world
        .get_block_entity(pos)
        .expect("banner block entity")
        .apply_components_from_item_stack(&item);
}

fn use_map_on(player: &Arc<Player>, world: &Arc<World>, pos: BlockPos) -> InteractionResult {
    let hit = BlockHitResult {
        location: pos.get_center(),
        direction: Direction::Up,
        block_pos: pos,
        miss: false,
        inside: false,
        world_border_hit: false,
    };
    let mut context = UseOnContext::new(
        player,
        InteractionHand::MainHand,
        hit,
        world,
        Arc::clone(&player.inventory),
    );
    MapItem.use_on(&mut context)
}

fn banner_marker(
    data: &MapItemSavedData,
    key: &str,
) -> Option<(i8, i8, i8, Option<TextComponent>)> {
    data.get_decorations()
        .find(|(found, _)| *found == key)
        .map(|(_, decoration)| {
            assert_eq!(
                decoration.decoration_type().key,
                vanilla_map_decoration_types::BANNER_LIME.key
            );
            (
                decoration.x(),
                decoration.y(),
                decoration.rot(),
                decoration.name().cloned(),
            )
        })
}

#[test]
fn using_a_map_on_a_banner_toggles_its_marker() {
    let fixture = loaded_world("map_banner_toggle", 0);
    let world = &fixture.world;
    floor_chunk(world, ChunkPos::new(0, 0));
    let pos = BlockPos::new(3, FLOOR_Y + 1, 4);
    place_banner(world, pos, "Camp");
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let (player, _) = player_at(world, "Scout", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack);

    assert_eq!(use_map_on(&player, world, pos), InteractionResult::Success);
    assert_eq!(
        banner_marker(&data.lock(), "banner-3,64,4"),
        Some((7, 9, 8, Some(TextComponent::plain("Camp"))))
    );
    assert!(data.lock().get_banners().next().is_some());

    name_banner(world, pos, "Fort");
    assert_eq!(use_map_on(&player, world, pos), InteractionResult::Success);
    assert_eq!(
        banner_marker(&data.lock(), "banner-3,64,4"),
        Some((7, 9, 8, Some(TextComponent::plain("Fort")))),
        "a changed banner is marked again rather than removed"
    );

    assert_eq!(use_map_on(&player, world, pos), InteractionResult::Success);
    assert_eq!(banner_marker(&data.lock(), "banner-3,64,4"), None);
    assert!(data.lock().get_banners().next().is_none());
    assert!(
        !data.lock().is_tracked_count_over_limit(0),
        "removing the marker uncounts it"
    );

    assert_eq!(
        use_map_on(&player, world, BlockPos::new(3, FLOOR_Y, 4)),
        InteractionResult::Pass,
        "other blocks use the default item behavior"
    );
}

#[test]
fn banners_off_the_map_or_without_a_map_cannot_be_marked() {
    let fixture = loaded_world("map_banner_far", 0);
    let world = &fixture.world;
    let pos = BlockPos::new(3, FLOOR_Y + 1, 4);
    place_banner(world, pos, "Far");
    let (_, far_data, mut stack) = new_map(world, 1000, 0, 0);
    let (player, _) = player_at(world, "Scout", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack.clone());

    assert_eq!(use_map_on(&player, world, pos), InteractionResult::Fail);
    assert!(far_data.lock().get_banners().next().is_none());

    stack.set(MAP_ID, MapId::new(99));
    player.inventory.lock().set_item(0, stack);
    assert_eq!(
        use_map_on(&player, world, pos),
        InteractionResult::Success,
        "an unknown map still claims the click"
    );
}

#[test]
fn banners_are_refused_once_the_map_tracks_too_many_markers() {
    let fixture = loaded_world("map_banner_limit", 0);
    let world = &fixture.world;
    let pos = BlockPos::new(3, FLOOR_Y + 1, 4);
    place_banner(world, pos, "Late");
    let (_, data, mut stack) = new_map(world, 0, 0, 0);
    let marker = MapDecorationEntry::new(
        RegistryReference::new(&vanilla_map_decoration_types::RED_MARKER),
        0.0,
        0.0,
        0.0,
    );
    stack.set(
        MAP_DECORATIONS,
        MapDecorations::new(
            (0..TRACKED_DECORATION_LIMIT)
                .map(|index| (format!("marker-{index}"), marker.clone()))
                .collect::<BTreeMap<_, _>>(),
        ),
    );
    let (player, _) = player_at(world, "Scout", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack.clone());
    data.lock().tick_carried_by(&player, &stack, None);
    assert!(
        data.lock()
            .is_tracked_count_over_limit(TRACKED_DECORATION_LIMIT),
        "the player and the counted markers pass the limit"
    );

    assert_eq!(use_map_on(&player, world, pos), InteractionResult::Fail);
    assert!(data.lock().get_banners().next().is_none());
}

#[test]
fn scanning_only_checks_banners_in_the_scanned_column() {
    let fixture = loaded_world("map_banner_column", 0);
    let world = &fixture.world;
    floor_chunk(world, ChunkPos::new(0, 0));
    let mut persistent =
        MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, world.key.clone(), false)
            .to_persistent();
    // Chunk (0, 2) is not loaded, so its column is never scanned.
    persistent.banners.push(PersistentMapBanner {
        pos: [2, FLOOR_Y + 1, 40],
        color: "lime".to_owned(),
        name: None,
    });
    let mut data = MapItemSavedData::from_persistent(persistent, false).expect("valid map");
    let (player, _) = player_at(world, "Scout", DVec3::new(0.5, 64.0, 0.5));

    for _ in 0..16 {
        MapItem::update(world, &player, &mut data);
    }

    assert_eq!(
        data.get_banners().map(MapBanner::pos).collect::<Vec<_>>(),
        vec![BlockPos::new(2, FLOOR_Y + 1, 40)]
    );
}

#[test]
fn scanning_drops_markers_of_changed_or_broken_banners() {
    let fixture = loaded_world("map_banner_check", 0);
    let world = &fixture.world;
    floor_chunk(world, ChunkPos::new(0, 0));
    let kept = BlockPos::new(2, FLOOR_Y + 1, 2);
    let renamed = BlockPos::new(4, FLOOR_Y + 1, 2);
    let broken = BlockPos::new(6, FLOOR_Y + 1, 2);
    for pos in [kept, renamed, broken] {
        place_banner(world, pos, "Flag");
    }
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let (player, _) = player_at(world, "Scout", DVec3::new(0.5, 64.0, 0.5));
    player.inventory.lock().set_item(0, stack);
    for pos in [kept, renamed, broken] {
        assert_eq!(use_map_on(&player, world, pos), InteractionResult::Success);
    }
    name_banner(world, renamed, "Renamed");
    set(world, broken, vanilla_blocks::AIR.default_state());

    let mut data = data.lock();
    for _ in 0..16 {
        MapItem::update(world, &player, &mut data);
    }

    let banners = data.get_banners().map(MapBanner::pos).collect::<Vec<_>>();
    assert_eq!(banners, vec![kept]);
    assert!(banner_marker(&data, "banner-4,64,2").is_none());
    assert!(banner_marker(&data, "banner-6,64,2").is_none());
    assert!(data.is_dirty());
}
