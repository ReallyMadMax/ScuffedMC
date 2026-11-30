//! Pandas: genes, breeding, sneezing, eating, moods, fighting, saving and spawning.

mod behavior;
mod breeding;
mod combat;
mod genes;
mod saving;
mod spawning;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::PandaEntity;
use super::gene::Gene;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The grass floor's top layer; pandas stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// Glass walls this tall fence the field in.
const WALL_HEIGHT: i32 = 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A loaded, glass-walled grass field whose top is at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    init();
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
            if x == FIELD_MIN || x == FIELD_MAX || z == FIELD_MIN || z == FIELD_MAX {
                for y in FLOOR_Y + 1..=FLOOR_Y + WALL_HEIGHT {
                    assert!(world.set_block(
                        BlockPos::new(x, y, z),
                        vanilla_blocks::GLASS.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }
    fixture
}

/// Standing on the floor at block column `x`, `z`.
fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// The block on top of the floor at column `x`, `z`.
const fn block_on_floor(x: i32, z: i32) -> BlockPos {
    BlockPos::new(x, FLOOR_Y + 1, z)
}

/// Adds a fresh adult panda at `position` showing `gene`.
fn spawn_panda(world: &Arc<World>, position: DVec3, gene: Gene) -> Arc<PandaEntity> {
    let panda = Arc::new(PandaEntity::new(
        &vanilla_entities::PANDA,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    panda.set_main_gene(gene);
    panda.set_hidden_gene(gene);
    panda.set_attributes();
    world
        .try_add_entity(Arc::<PandaEntity>::clone(&panda))
        .expect("the panda attaches to the loaded chunk");
    panda
}

/// Advances the clock once and ticks every panda, as the world's entity tick does.
fn tick(world: &World, pandas: &[&Arc<PandaEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for panda in pandas {
        panda.advance_tick_count();
        Arc::<PandaEntity>::clone(panda).tick();
    }
}

/// Ticks `pandas` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    pandas: &[&Arc<PandaEntity>],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, pandas);
        done()
    })
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Keeper", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn interact(player: &Player, panda: &PandaEntity) -> InteractionResult {
    player.interact_on(panda, InteractionHand::MainHand, DVec3::ZERO)
}

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}

fn save(panda: &PandaEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    LivingEntity::save_persistent_living_data(panda, &mut nbt);
    panda.save_additional(&mut nbt);
    nbt
}

fn reload(world: &Arc<World>, nbt: &NbtCompound) -> Arc<PandaEntity> {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    let loaded = Arc::new(PandaEntity::new(
        &vanilla_entities::PANDA,
        next_entity_id(),
        DVec3::ZERO,
        Arc::downgrade(world),
    ));
    LivingEntity::load_persistent_living_data(loaded.as_ref(), (&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}

/// Every panda in the loaded field.
fn pandas(world: &World) -> Vec<SharedEntity> {
    let min = f64::from(FIELD_MIN);
    let max = f64::from(FIELD_MAX + 1);
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(min, f64::from(FLOOR_Y), min, max, 320.0, max),
        |entity| entity.entity_type() == &vanilla_entities::PANDA && !entity.is_removed(),
    )
}
