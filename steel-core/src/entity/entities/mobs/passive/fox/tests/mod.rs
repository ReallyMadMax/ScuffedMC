//! Foxes: variants, trust, the mouth item, sleeping and sheltering, hunting and foraging.

mod behaviors;
mod core;
mod hunting;
mod items;

use std::io::Cursor;
use std::ops::RangeInclusive;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::FoxEntity;
use crate::behavior::init_behaviors;
use crate::entity::{
    Entity, EntitySpawnReason, Mob, SharedEntity, init_entities, next_entity_id,
    snapshot_old_pos_and_rot_for_tick,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// The top of the meadow's floor; foxes stand one block above it.
const FLOOR_Y: i32 = 63;
/// The meadow spans these chunks on both axes...
const MEADOW_CHUNKS: RangeInclusive<i32> = -1..=1;
/// ...walled in by stone this tall at its edges, out of reach of unloaded chunks.
const WALL_HEIGHT: i32 = 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A walled grass meadow of `biome` across [`MEADOW_CHUNKS`].
fn meadow(key: &'static str, biome: BiomeRef) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in MEADOW_CHUNKS {
        for chunk_z in MEADOW_CHUNKS {
            insert_ready_full_chunk_with_biome(world, ChunkPos::new(chunk_x, chunk_z), biome);
        }
    }
    let min = MEADOW_CHUNKS.start() * 16;
    let max = (MEADOW_CHUNKS.end() + 1) * 16 - 1;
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

/// Standing on the meadow at block column `x`, `z`.
fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// Adds a fresh adult fox at `position`, without the prey goals spawning gives it.
fn fox(world: &Arc<World>, position: DVec3) -> Arc<FoxEntity> {
    let fox = Arc::new(FoxEntity::new(
        &vanilla_entities::FOX,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<FoxEntity>::clone(&fox))
        .expect("the fox attaches to the loaded chunk");
    fox
}

/// A fox spawned as from a spawn egg, so it hunts, with nothing in its mouth.
fn spawned_fox(world: &Arc<World>, position: DVec3) -> Arc<FoxEntity> {
    let fox = fox(world, position);
    let difficulty = world.get_current_difficulty_at(fox.block_position());
    let _ = Mob::finalize_spawn(
        fox.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::SpawnItemUse,
        None,
    );
    fox.set_mouth_item(ItemStack::empty());
    fox
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Explorer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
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

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}

/// Saves `entity` and loads the saved NBT into `into`, returning the NBT.
fn save_and_load(entity: &dyn Entity, into: &dyn Entity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    entity.save_additional(&mut nbt);
    load(into, &nbt);
    nbt
}

fn load(into: &dyn Entity, nbt: &NbtCompound) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    into.load_additional((&borrowed).into());
}
