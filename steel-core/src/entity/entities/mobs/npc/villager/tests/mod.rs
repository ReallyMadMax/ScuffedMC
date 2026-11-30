//! Villager tests in a loaded, walled field.

mod brain;
mod core;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::VillagerEntity;
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::{Entity as _, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

/// The floor's top layer; mobs stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// Walls one block in from the field's edge keep walkers off the unloaded rim.
const WALL_MIN: i32 = FIELD_MIN + 1;
const WALL_MAX: i32 = FIELD_MAX - 1;

/// A loaded, walled field of grass whose top is at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::GRASS_BLOCK.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
            if x == WALL_MIN || x == WALL_MAX || z == WALL_MIN || z == WALL_MAX {
                for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
                    assert!(world.set_block(
                        BlockPos::new(x, y, z),
                        vanilla_blocks::STONE.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }
    fixture
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

fn spawn_villager(world: &Arc<World>, position: DVec3) -> Arc<VillagerEntity> {
    let villager = Arc::new(VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<VillagerEntity>::clone(&villager))
        .expect("the villager attaches to the loaded chunk");
    villager
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Customer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}
