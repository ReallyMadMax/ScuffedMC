//! Polar bears: anger, cub protection, panicking cubs, standing attacks and spawning.

mod ai;
mod core;

use std::io::Cursor;
use std::ops::RangeInclusive;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::PolarBearEntity;
use crate::behavior::init_behaviors;
use crate::entity::{
    AgeableMob, Entity, Mob, SharedEntity, init_entities, next_entity_id,
    snapshot_old_pos_and_rot_for_tick,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// The top of the field's floor; bears stand one block above it.
const FLOOR_Y: i32 = 63;
/// The field spans these chunks on both axes...
const FIELD_CHUNKS: RangeInclusive<i32> = -1..=1;
/// ...walled in by stone this tall at its edges.
const WALL_HEIGHT: i32 = 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A walled grass field of `biome` across [`FIELD_CHUNKS`].
fn field(key: &'static str, biome: BiomeRef) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in FIELD_CHUNKS {
        for chunk_z in FIELD_CHUNKS {
            insert_ready_full_chunk_with_biome(world, ChunkPos::new(chunk_x, chunk_z), biome);
        }
    }
    let min = FIELD_CHUNKS.start() * 16;
    let max = (FIELD_CHUNKS.end() + 1) * 16 - 1;
    for x in min..=max {
        for z in min..=max {
            set(
                world,
                BlockPos::new(x, FLOOR_Y, z),
                &vanilla_blocks::GRASS_BLOCK,
            );
            if x == min || x == max || z == min || z == max {
                for y in 1..=WALL_HEIGHT {
                    set(
                        world,
                        BlockPos::new(x, FLOOR_Y + y, z),
                        &vanilla_blocks::STONE,
                    );
                }
            }
        }
    }
    fixture
}

/// Standing on the field at block column `x`, `z`.
fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// Adds a fresh adult polar bear at `position`.
fn bear(world: &Arc<World>, position: DVec3) -> Arc<PolarBearEntity> {
    let bear = Arc::new(PolarBearEntity::new(
        &vanilla_entities::POLAR_BEAR,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PolarBearEntity>::clone(&bear))
        .expect("the bear attaches to the loaded chunk");
    bear
}

/// Adds a cub at `position`.
fn cub(world: &Arc<World>, position: DVec3) -> Arc<PolarBearEntity> {
    let cub = bear(world, position);
    cub.set_baby(true);
    assert!(AgeableMob::is_baby(cub.as_ref()));
    cub
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Explorer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn shared(bear: &Arc<PolarBearEntity>) -> SharedEntity {
    Arc::<PolarBearEntity>::clone(bear)
}

/// Advances the clock and ticks `entities` once, as the world's entity tick does.
fn tick(world: &World, entities: &[SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for entity in entities {
        snapshot_old_pos_and_rot_for_tick(entity.as_ref());
        entity.advance_tick_count();
        Arc::clone(entity).tick();
    }
}

/// Ticks `entities` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    entities: &[SharedEntity],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, entities);
        done()
    })
}

/// Saves `entity` and loads the saved NBT into `into`, returning the NBT.
fn save_and_load(entity: &dyn Entity, into: &dyn Entity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    entity.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    into.load_additional((&borrowed).into());
    nbt
}
