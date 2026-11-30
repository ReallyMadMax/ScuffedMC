//! Fish schooling, buckets, puffing, variants, life on land and spawning.

mod bucket;
mod fleeing;
mod land;
mod loot;
mod pufferfish;
mod salmon;
mod schooling;
mod spawning;
mod tropical;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use crate::behavior::init_behaviors;
use crate::entity::{Entity, init_entities, next_entity_id};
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
/// Stone walls this thick line the chunk's west, north and south edges, and one block its
/// east edge past the dry ground. Vanilla finds no fluid around an entity that reaches into
/// an unloaded chunk, so a fish swimming to the chunk's edge sank as if out of water, died
/// of the fall onto the floor and stopped ticking, freezing whatever a test waited for.
const WALL_THICKNESS: i32 = 2;
const WALL_TOP_Y: i32 = WATER_TOP_Y + 2;
/// Where fish swim, inside the pool.
const IN_WATER: DVec3 = DVec3::new(6.5, 56.0, 8.5);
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
/// [`POOL_EDGE_X`], walled in [`WALL_THICKNESS`] blocks from the chunk's edges so nothing
/// reaches unloaded chunks.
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
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
            for y in FLOOR_Y + 1..=WALL_TOP_Y {
                let block = if is_wall(x, z) {
                    &vanilla_blocks::STONE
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

/// Adds `entity` to `world`.
fn spawn<E: Entity + 'static>(world: &Arc<World>, entity: E) -> Arc<E> {
    let entity = Arc::new(entity);
    world
        .try_add_entity(Arc::<E>::clone(&entity))
        .expect("the entity attaches to the loaded chunk");
    entity
}

/// Ticks `entities` once each, a game tick apart.
fn tick_all(world: &World, entities: &[Arc<dyn Entity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for entity in entities {
        if !entity.is_removed() {
            Arc::clone(entity).tick();
        }
    }
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Angler", next_entity_id()).build();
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

/// Saves `entity`'s extra NBT, then loads it into `into`.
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
