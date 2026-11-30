//! Axolotl variants, buckets, breeding, playing dead, hunting, drying out and spawning.

mod air;
mod brain;
mod bucket;
mod core;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as BorrowedNbtCompoundView, read_compound};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::AxolotlEntity;
use crate::behavior::init_behaviors;
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The clay floor; water fills `FLOOR_Y + 1..=WATER_TOP_Y` west of [`POOL_EDGE_X`].
const FLOOR_Y: i32 = 40;
const WATER_TOP_Y: i32 = 44;
/// The pool covers `x < POOL_EDGE_X`; east of it is dry clay.
const POOL_EDGE_X: i32 = 10;
/// Clay walls this thick line the chunk's west, north and south edges, one block its east.
const WALL_THICKNESS: i32 = 2;
const WALL_TOP_Y: i32 = WATER_TOP_Y + 2;
/// Deep in the pool, clear of its edges.
const IN_WATER: DVec3 = DVec3::new(5.5, 42.0, 8.5);
/// Dry ground east of the pool.
const ON_LAND: DVec3 = DVec3::new(13.5, 41.0, 8.5);

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A chunk with a clay floor at [`FLOOR_Y`] and a pool west of [`POOL_EDGE_X`], walled in
/// [`WALL_THICKNESS`] blocks from the chunk's edges so nothing reaches unloaded chunks.
fn pool(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let is_wall = |x: i32, z: i32| {
        x < WALL_THICKNESS || z < WALL_THICKNESS || x >= 16 - 1 || z >= 16 - WALL_THICKNESS
    };
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::CLAY);
            for y in FLOOR_Y + 1..=WALL_TOP_Y {
                let block = if is_wall(x, z) {
                    &vanilla_blocks::CLAY
                } else if x < POOL_EDGE_X && y <= WATER_TOP_Y {
                    &vanilla_blocks::WATER
                } else {
                    continue;
                };
                set(world, BlockPos::new(x, y, z), block);
            }
        }
    }
    fixture
}

/// Adds a fresh adult axolotl at `position`.
fn axolotl(world: &Arc<World>, position: DVec3) -> Arc<AxolotlEntity> {
    let axolotl = Arc::new(AxolotlEntity::new(
        &vanilla_entities::AXOLOTL,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<AxolotlEntity>::clone(&axolotl))
        .expect("the axolotl attaches to the loaded chunk");
    axolotl.refresh_fluid_contact();
    axolotl
}

fn tick(world: &World, entities: &[&SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for entity in entities {
        Arc::clone(entity).tick();
    }
}

/// Ticks `entities` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    entities: &[&SharedEntity],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, entities);
        done()
    })
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Caver", next_entity_id()).build();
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

/// Loads the entity-specific fields of `nbt` into `into`.
fn load(into: &dyn Entity, nbt: &NbtCompound) {
    with_borrowed(nbt, |borrowed| into.load_additional(borrowed));
}

/// Loads the living fields of `nbt`, the brain among them, into `into`.
fn load_persistent(into: &dyn LivingEntity, nbt: &NbtCompound) {
    with_borrowed(nbt, |borrowed| into.load_persistent_living_data(borrowed));
}

fn with_borrowed(nbt: &NbtCompound, read: impl FnOnce(BorrowedNbtCompoundView<'_, '_>)) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    read((&borrowed).into());
}
