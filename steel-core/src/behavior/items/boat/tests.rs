use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, WorldAabb};

use crate::behavior::{ITEM_BEHAVIORS, InteractionResult, UseItemContext};
use crate::bootstrap::init_globals;
use crate::entity::{Entity as _, SharedEntity, next_entity_id};
use crate::player::Player;
use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const WATER_Y: i32 = 63;
const PLAYER_Y: f64 = 65.0;
const LOOK_DOWN: f32 = 90.0;
const FACING_YAW: f32 = 37.0;
const SEARCH_SIZE: f64 = 8.0;

fn boater(world: &Arc<World>, game_mode: GameType) -> Arc<Player> {
    init_globals();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 4..12 {
        for z in 4..12 {
            assert!(world.set_block(
                BlockPos::new(x, WATER_Y, z),
                vanilla_blocks::WATER.default_state(),
                UpdateFlags::UPDATE_NONE,
            ));
        }
    }
    let player = TestPlayerBuilder::new(Arc::clone(world), "Boater", next_entity_id()).build();
    player.set_client_loaded(true);
    player.restore_game_modes(game_mode, None);
    player.abilities.lock().update_for_game_mode(game_mode);
    player.snap_to(DVec3::new(8.5, PLAYER_Y, 8.5), FACING_YAW, LOOK_DOWN);
    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::new(&vanilla_items::OAK_BOAT));
    player
}

fn use_boat(player: &Arc<Player>, world: &Arc<World>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        world,
        Arc::clone(&player.inventory),
    );
    ITEM_BEHAVIORS
        .get_behavior(&vanilla_items::OAK_BOAT)
        .use_item(&mut context)
}

fn boats_near(world: &World, player: &Player) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(player.position(), SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| entity.entity_type() == &vanilla_entities::OAK_BOAT,
    )
}

#[test]
fn a_boat_used_on_water_is_placed_facing_the_player() {
    let fixture = fresh_test_world("boat_item_place");
    let world = &fixture.world;
    let player = boater(world, GameType::Survival);

    assert_eq!(use_boat(&player, world), InteractionResult::Success);

    let boats = boats_near(world, &player);
    assert_eq!(boats.len(), 1);
    assert!((boats[0].rotation().0 - FACING_YAW).abs() < f32::EPSILON);
    assert!(player.inventory.lock().get_selected_item().is_empty());
    let boat_used = vanilla_stat_types::ITEM_USED.get(&vanilla_items::OAK_BOAT);
    assert_eq!(
        player
            .stats()
            .into_iter()
            .find(|(stat, _)| *stat == boat_used)
            .map(|(_, count)| count),
        Some(1)
    );
}

#[test]
fn a_creative_player_keeps_the_boat_item() {
    let fixture = fresh_test_world("boat_item_creative");
    let world = &fixture.world;
    let player = boater(world, GameType::Creative);

    assert_eq!(use_boat(&player, world), InteractionResult::Success);

    assert_eq!(boats_near(world, &player).len(), 1);
    assert!(
        player
            .inventory
            .lock()
            .get_selected_item()
            .is(&vanilla_items::OAK_BOAT)
    );
}

#[test]
fn a_boat_aimed_at_nothing_is_not_placed() {
    let fixture = fresh_test_world("boat_item_miss");
    let world = &fixture.world;
    let player = boater(world, GameType::Survival);
    player.snap_to(DVec3::new(8.5, PLAYER_Y, 8.5), FACING_YAW, -LOOK_DOWN);

    assert_eq!(use_boat(&player, world), InteractionResult::Pass);
    assert!(boats_near(world, &player).is_empty());
}
