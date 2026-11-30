//! Snow golem snowballs, snow trail, melting, shearing and saving.

mod combat;
mod shearing;
mod trail;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::SnowGolemEntity;
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::{Entity, SharedEntity, init_entities, next_entity_id};
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
    insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// The floor's top layer; mobs stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunk's blocks run from 0 to this, on both horizontal axes.
const CHUNK_MAX: i32 = 15;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

/// Lays a stone floor over chunk (0, 0), the only loaded chunk.
fn lay_floor(world: &Arc<World>) {
    for x in 0..=CHUNK_MAX {
        for z in 0..=CHUNK_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
}

/// A loaded chunk of plains with a stone floor at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    lay_floor(&fixture.world);
    fixture
}

/// Like [`field`], all of `biome`.
fn field_in(key: &'static str, biome: BiomeRef) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk_with_biome(&fixture.world, ChunkPos::new(0, 0), biome);
    lay_floor(&fixture.world);
    fixture
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

fn spawn_golem(world: &Arc<World>, position: DVec3) -> Arc<SnowGolemEntity> {
    let golem = Arc::new(SnowGolemEntity::new(
        &vanilla_entities::SNOW_GOLEM,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(shared(&golem))
        .expect("the golem attaches to the loaded chunk");
    golem
}

/// Advances the clock and ticks `golem` once, as the world's entity tick does.
fn tick(world: &World, golem: &Arc<SnowGolemEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    golem.advance_tick_count();
    Arc::<SnowGolemEntity>::clone(golem).tick();
}

/// Shares `entity` as the world holds it.
fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}
