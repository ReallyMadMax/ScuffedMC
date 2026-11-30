use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, WorldAabb};

use super::{DriedGhastBlock, HYDRATION_TICK_DELAY};
use crate::behavior::block::BlockBehavior;
use crate::behavior::context::{
    BlockHitResult, BlockPlaceContext, PlacementOrientation, PlacementSource,
};
use crate::behavior::init_behaviors;
use crate::entity::{SharedEntity, init_entities};
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const GHAST_POS: BlockPos = BlockPos::new(8, 64, 8);
const BABY_START_AGE: i32 = -24_000;
/// A player looking west places it facing east.
const WEST_YAW: f32 = 90.0;
const EAST_YAW: f32 = 270.0;

fn nest(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(GHAST_POS));
    assert!(fixture.world.set_block(
        GHAST_POS.below(),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fixture
}

fn dried_ghast(waterlogged: bool, hydration: u8, facing: Direction) -> BlockStateId {
    vanilla_blocks::DRIED_GHAST
        .default_state()
        .set_value(&BlockStateProperties::WATERLOGGED, waterlogged)
        .set_value(
            &BlockStateProperties::DRIED_GHAST_HYDRATION_LEVELS,
            hydration,
        )
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
}

fn place(world: &Arc<World>, state: BlockStateId) {
    assert!(world.set_block(GHAST_POS, state, UpdateFlags::UPDATE_ALL));
}

fn behavior() -> DriedGhastBlock {
    DriedGhastBlock::new(&vanilla_blocks::DRIED_GHAST)
}

/// Ticks until the dried ghast's scheduled tick runs, or `None` without one.
fn scheduled_delay(world: &Arc<World>) -> Option<i32> {
    world
        .chunk_map
        .with_full_chunk(ChunkPos::from_block_pos(GHAST_POS), |chunk| {
            chunk.scheduled_tick_snapshot()
        })
        .and_then(|snapshot| {
            snapshot
                .block
                .iter()
                .find(|tick| {
                    tick.pos == GHAST_POS && tick.tick_type == &vanilla_blocks::DRIED_GHAST
                })
                .map(|tick| tick.delay)
        })
}

/// Runs a random tick, then waits out and runs the tick it scheduled.
fn random_then_scheduled_tick(world: &Arc<World>) {
    behavior().random_tick(world.get_block_state(GHAST_POS), world, GHAST_POS);
    let delay = scheduled_delay(world).expect("the random tick schedules a hydration tick");
    assert_eq!(delay, HYDRATION_TICK_DELAY);
    let due = world.game_time() + i64::from(delay);
    advance_test_game_time_to(world, due);
    world
        .chunk_map
        .tick_game(world, due.cast_unsigned(), 0, true);
}

fn hydration(world: &World) -> u8 {
    DriedGhastBlock::hydration_level(world.get_block_state(GHAST_POS))
}

fn ghasts(world: &World) -> Vec<SharedEntity> {
    world.get_entities_of_class_matching(
        &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
        |entity| entity.entity_type() == &vanilla_entities::HAPPY_GHAST,
    )
}

#[test]
fn waterlogged_dried_ghasts_hydrate_one_level_per_scheduled_tick() {
    let fixture = nest("dried_ghast_hydrates");
    let world = &fixture.world;
    place(world, dried_ghast(true, 0, Direction::North));

    for level in 1..=3 {
        random_then_scheduled_tick(world);
        assert_eq!(hydration(world), level);
        assert!(ghasts(world).is_empty());
    }
}

#[test]
fn dry_dried_ghasts_dry_out_and_stop_ticking_once_dry() {
    let fixture = nest("dried_ghast_dries");
    let world = &fixture.world;
    place(world, dried_ghast(false, 2, Direction::North));

    random_then_scheduled_tick(world);
    assert_eq!(hydration(world), 1);
    random_then_scheduled_tick(world);
    assert_eq!(hydration(world), 0);

    behavior().random_tick(world.get_block_state(GHAST_POS), world, GHAST_POS);
    assert_eq!(
        scheduled_delay(world),
        None,
        "a dry ghast has nothing to do"
    );
}

#[test]
fn a_fully_hydrated_dried_ghast_hatches_one_ghastling_facing_its_way() {
    let fixture = nest("dried_ghast_hatches");
    let world = &fixture.world;
    place(world, dried_ghast(true, 3, Direction::East));

    random_then_scheduled_tick(world);

    assert_eq!(
        world.get_block_state(GHAST_POS),
        vanilla_blocks::WATER.default_state(),
        "the block is removed, leaving its water"
    );
    let ghasts = ghasts(world);
    assert_eq!(ghasts.len(), 1, "one ghastling hatches");
    let ghastling = &ghasts[0];
    assert_eq!(ghastling.position(), GHAST_POS.get_bottom_center());
    assert_eq!(ghastling.rotation(), (EAST_YAW, 0.0));
    let living = ghastling.as_living_entity().expect("ghastlings live");
    assert_eq!(living.y_head_rot(), EAST_YAW);
    assert!(living.is_baby());
    let ageable = ghastling.as_ageable_mob().expect("ghastlings age");
    assert_eq!(ageable.get_age(), BABY_START_AGE);
    let mob = ghastling.as_mob().expect("ghastlings are mobs");
    assert!(
        !mob.is_persistence_required(),
        "vanilla leaves hatchlings despawnable"
    );
}

#[test]
fn placement_faces_the_player_and_waterlogs_in_water() {
    let fixture = nest("dried_ghast_placement");
    let world = &fixture.world;
    let place_state = |world: &Arc<World>| {
        let mut stack = ItemStack::new(&vanilla_items::DRIED_GHAST);
        let source = PlacementSource::direct(
            None,
            InteractionHand::MainHand,
            &mut stack,
            PlacementOrientation::Player {
                rotation: WEST_YAW,
                pitch: 0.0,
            },
            false,
        );
        let hit_result = BlockHitResult {
            location: DVec3::ZERO,
            direction: Direction::Up,
            block_pos: GHAST_POS,
            miss: false,
            inside: false,
            world_border_hit: false,
        };
        behavior().get_state_for_placement(&BlockPlaceContext::new(world, source, &hit_result))
    };

    assert_eq!(
        place_state(world),
        Some(dried_ghast(false, 0, Direction::East))
    );
    place(world, vanilla_blocks::WATER.default_state());
    assert_eq!(
        place_state(world),
        Some(dried_ghast(true, 0, Direction::East))
    );
}

#[test]
fn hydration_changes_keep_facing_and_water() {
    let fixture = nest("dried_ghast_state");
    let world = &fixture.world;
    place(world, dried_ghast(true, 1, Direction::West));

    random_then_scheduled_tick(world);

    assert_eq!(
        world.get_block_state(GHAST_POS),
        dried_ghast(true, 2, Direction::West)
    );
}
