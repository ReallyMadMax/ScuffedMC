//! Slime and magma cube size, splitting, contact damage, saving, spawning and loot.

mod ai;
mod contact;
mod fire;
mod loot;
mod oozing;
mod saving;
mod size;
mod spawning;
mod splitting;
mod sulfur_cube;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::{MagmaCubeEntity, SlimeEntity};
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::{AbstractCubeMob, Entity, SharedEntity, init_entities, next_entity_id};
use crate::test_support::{TestWorld, advance_test_game_time_to, fresh_test_world};
use crate::test_support::{insert_ready_full_chunk, legacy_random_where};
use crate::world::World;

/// The floor's top layer; mobs stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;

/// A loaded field of stone whose top is at [`FLOOR_Y`].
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
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
    fixture
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

/// Adds a slime of `size` with full health at `position`.
fn spawn_slime(world: &Arc<World>, position: DVec3, size: i32) -> Arc<SlimeEntity> {
    let slime = Arc::new(SlimeEntity::new(
        &vanilla_entities::SLIME,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    slime.set_size(size, true);
    world
        .try_add_entity(Arc::<SlimeEntity>::clone(&slime))
        .expect("the slime attaches to the loaded chunk");
    slime
}

/// Adds a magma cube of `size` with full health at `position`.
fn spawn_magma_cube(world: &Arc<World>, position: DVec3, size: i32) -> Arc<MagmaCubeEntity> {
    let magma_cube = Arc::new(MagmaCubeEntity::new(
        &vanilla_entities::MAGMA_CUBE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    magma_cube.set_size(size, true);
    world
        .try_add_entity(Arc::<MagmaCubeEntity>::clone(&magma_cube))
        .expect("the magma cube attaches to the loaded chunk");
    magma_cube
}

/// Advances the clock and ticks `entity` once, as the world's entity tick does.
fn tick<E: Entity + 'static>(world: &World, entity: &Arc<E>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    entity.advance_tick_count();
    Arc::<E>::clone(entity).tick();
}

/// Ticks `entity` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until<E: Entity + 'static>(
    world: &World,
    entity: &Arc<E>,
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, entity);
        done()
    })
}

/// The cube mobs of `entity_type` in the world other than `except`.
fn cubes_of_type(
    world: &World,
    entity_type: EntityTypeRef,
    except: &dyn Entity,
) -> Vec<SharedEntity> {
    let except = except.id();
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(
            f64::from(FIELD_MIN),
            f64::from(FLOOR_Y - 16),
            f64::from(FIELD_MIN),
            f64::from(FIELD_MAX + 1),
            f64::from(FLOOR_Y + 32),
            f64::from(FIELD_MAX + 1),
        ),
        |entity| entity.entity_type() == entity_type && entity.id() != except,
    )
}

/// Exclusive bound of the slime-chunk roll, vanilla `nextInt(10)`.
const SLIME_CHUNK_ROLL_BOUND: i32 = 10;
/// Exclusive bound of the surface light roll, vanilla `nextInt(8)`.
const SURFACE_LIGHT_ROLL_BOUND: i32 = 8;
/// A surface chance roll this low beats every moon phase but the new moon.
const LOW_CHANCE_ROLL: f32 = 0.1;
/// A surface chance roll this high loses to every moon phase.
const HIGH_CHANCE_ROLL: f32 = 0.9;

/// A random whose first draw, the slime-chunk roll, is `roll`.
fn slime_chunk_roll(roll: i32) -> RandomSource {
    legacy_random_where(|random| random.next_i32_bounded(SLIME_CHUNK_ROLL_BOUND) == roll)
}

/// A random whose surface chance roll is low or high, followed by light roll `0`.
fn surface_rolls(low_chance: bool) -> RandomSource {
    legacy_random_where(|random| {
        let chance = random.next_f32();
        let chance_ok = if low_chance {
            chance < LOW_CHANCE_ROLL
        } else {
            chance > HIGH_CHANCE_ROLL
        };
        chance_ok && random.next_i32_bounded(SURFACE_LIGHT_ROLL_BOUND) == 0
    })
}
