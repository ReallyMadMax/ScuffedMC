//! Bees: saving, stinging, hives, pollination, crop growth and breeding.

mod ai;
mod combat;
mod flowers;
mod hive;
mod hive_block;
mod saving;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_world_clocks,
};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::BeeEntity;
use crate::behavior::init_behaviors;
use crate::block_entity::entities::BeehiveBlockEntity;
use crate::block_entity::{BlockEntity, init_block_entities};
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The grass floor's top layer; things stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// Glass walls this tall fence the loaded field in, so no bee flies off its edge.
const WALL_HEIGHT: i32 = 24;
/// Bees and hives work at noon, when bees leave their hives.
const NOON: i64 = 6_000;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A loaded grass field whose top is at [`FLOOR_Y`], walled in with glass, at noon.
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
            let edge = x == FIELD_MIN || x == FIELD_MAX || z == FIELD_MIN || z == FIELD_MAX;
            if edge {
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
    set_time_of_day(world, NOON);
    fixture
}

/// Sets the overworld clock to `ticks` into the day.
fn set_time_of_day(world: &World, ticks: i64) {
    assert_eq!(
        world
            .level_data
            .write()
            .world_clocks_mut()
            .set_total_ticks(&vanilla_world_clocks::OVERWORLD, ticks),
        Some(())
    );
}

/// A block position on top of the floor.
const fn on_floor(x: i32, z: i32) -> BlockPos {
    BlockPos::new(x, FLOOR_Y + 1, z)
}

fn center(pos: BlockPos) -> DVec3 {
    pos.get_center()
}

/// Adds a fresh adult bee at `position`.
fn spawn_bee(world: &Arc<World>, position: DVec3) -> Arc<BeeEntity> {
    let bee = Arc::new(BeeEntity::new(
        &vanilla_entities::BEE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<BeeEntity>::clone(&bee))
        .expect("the bee attaches to the loaded chunk");
    bee
}

/// Places a beehive at `pos` facing `facing`, returning the hive's block entity.
fn place_hive(world: &Arc<World>, pos: BlockPos, facing: Direction) {
    let state = vanilla_blocks::BEEHIVE
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing);
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_ALL));
    assert!(
        world.get_block_entity(pos).is_some(),
        "the hive has its block entity"
    );
}

/// Runs `f` on the hive at `pos`.
fn with_hive<R>(world: &World, pos: BlockPos, f: impl FnOnce(&BeehiveBlockEntity) -> R) -> R {
    let block_entity = world
        .get_block_entity(pos)
        .unwrap_or_else(|| panic!("no block entity at {pos:?}"));
    let hive = block_entity
        .downcast_ref::<BeehiveBlockEntity>()
        .unwrap_or_else(|| panic!("the block entity at {pos:?} is no hive"));
    f(hive)
}

fn honey_level(world: &World, pos: BlockPos) -> u8 {
    world
        .get_block_state(pos)
        .get_value(&BlockStateProperties::LEVEL_HONEY)
}

/// Every bee in the loaded field.
fn bees(world: &World) -> Vec<SharedEntity> {
    let min = f64::from(FIELD_MIN);
    let max = f64::from(FIELD_MAX + 1);
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(min, f64::from(FLOOR_Y), min, max, 320.0, max),
        |entity| entity.entity_type() == &vanilla_entities::BEE && !entity.is_removed(),
    )
}

/// Advances the clock and ticks `bee` once, as the world's entity tick does.
fn tick(world: &World, bee: &Arc<BeeEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    bee.advance_tick_count();
    Arc::<BeeEntity>::clone(bee).tick();
}

/// Ticks `bee` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    bee: &Arc<BeeEntity>,
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, bee);
        done()
    })
}

/// Ticks the hive's block entity once.
fn tick_hive(world: &Arc<World>, pos: BlockPos) {
    with_hive(world, pos, |hive| {
        BlockEntity::tick(hive, world);
    });
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Beekeeper", next_entity_id()).build();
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

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}

/// Saves `entity`'s persistent data and type-specific NBT.
fn save(bee: &BeeEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    LivingEntity::save_persistent_living_data(bee, &mut nbt);
    bee.save_additional(&mut nbt);
    nbt
}

/// Loads `nbt` into a fresh bee in `world`.
fn reload(world: &Arc<World>, nbt: &NbtCompound) -> Arc<BeeEntity> {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    let loaded = Arc::new(BeeEntity::new(
        &vanilla_entities::BEE,
        next_entity_id(),
        DVec3::ZERO,
        Arc::downgrade(world),
    ));
    LivingEntity::load_persistent_living_data(loaded.as_ref(), (&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}
