//! Dolphin feeding, breathing, swimming with players, playing and treasure hunting.

mod breathing;
mod feeding;
mod grace;
mod items;
mod treasure;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::DolphinEntity;
use crate::behavior::init_behaviors;
use crate::entity::{Entity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const FLOOR_Y: i32 = 50;
const WATER_TOP_Y: i32 = 62;
/// The pool covers `x < POOL_EDGE_X`; east of it is dry stone.
const POOL_EDGE_X: i32 = 12;
/// Deep in the pool, far from air.
const IN_WATER: DVec3 = DVec3::new(6.5, 55.0, 8.5);
/// Dry ground east of the pool.
const ON_LAND: DVec3 = DVec3::new(14.5, 51.0, 8.5);

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A chunk with a stone floor at [`FLOOR_Y`] and water up to [`WATER_TOP_Y`] west of
/// [`POOL_EDGE_X`].
fn pool(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
            if x < POOL_EDGE_X {
                for y in FLOOR_Y + 1..=WATER_TOP_Y {
                    set(world, BlockPos::new(x, y, z), &vanilla_blocks::WATER);
                }
            }
        }
    }
    fixture
}

fn dolphin(world: &Arc<World>, position: DVec3) -> Arc<DolphinEntity> {
    let dolphin = Arc::new(DolphinEntity::new(
        &vanilla_entities::DOLPHIN,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<DolphinEntity>::clone(&dolphin))
        .expect("the dolphin attaches to the loaded chunk");
    dolphin
}

/// Ticks `dolphin` once, a game tick later.
fn tick(world: &World, dolphin: &Arc<DolphinEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    let entity: SharedEntity = Arc::<DolphinEntity>::clone(dolphin);
    entity.tick();
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Diver", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}
