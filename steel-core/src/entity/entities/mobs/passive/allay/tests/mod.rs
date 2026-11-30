//! Allay interactions, item collection and delivery, note blocks, dancing, saving and
//! structure placement.

mod collecting;
mod dancing;
mod interaction;
mod note_blocks;
mod saving;
mod structures;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as BorrowedNbtCompoundView, read_compound};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::AllayEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The stone floor of the loaded area.
const FLOOR_Y: i32 = 63;
/// The floor spans this many chunks out from chunk (0, 0) in every direction.
const CHUNK_RADIUS: i32 = 1;
/// Walls this high line the outside of the loaded area, so nothing leaves it.
const WALL_HEIGHT: i32 = 24;
/// Where allays start: a few blocks above the floor of chunk (0, 0).
const ALLAY_START: DVec3 = DVec3::new(8.5, 66.0, 8.5);
/// Generous tick budget for AI tests.
const MAX_AI_TICKS: usize = 2400;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    init_block_entities();
}

/// Loaded chunks with a stone floor, walled in one block inside the loaded edge.
fn floor(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    let min = -CHUNK_RADIUS * 16;
    let max = (CHUNK_RADIUS + 1) * 16 - 1;
    for x in min..=max {
        for z in min..=max {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
            let is_wall = x == min || z == min || x == max || z == max;
            if is_wall {
                for y in FLOOR_Y + 1..=FLOOR_Y + WALL_HEIGHT {
                    set(world, BlockPos::new(x, y, z), &vanilla_blocks::STONE);
                }
            }
        }
    }
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_NONE));
}

/// Adds an allay at `position`.
fn allay(world: &Arc<World>, position: DVec3) -> Arc<AllayEntity> {
    let allay = Arc::new(AllayEntity::new(
        &vanilla_entities::ALLAY,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<AllayEntity>::clone(&allay))
        .expect("the allay attaches to the loaded chunk");
    allay
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    assert_eq!(player.game_mode(), GameType::Survival);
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

/// Right-clicks `allay` with the main hand.
fn interact(player: &Player, allay: &AllayEntity) -> InteractionResult {
    player.interact_on(allay, InteractionHand::MainHand, DVec3::ZERO)
}

fn stack(item: ItemRef, count: i32) -> ItemStack {
    ItemStack::new(item).copy_with_count(count)
}

/// Advances the clock and ticks `entities` once, as the world's entity tick does.
fn tick(world: &World, entities: &[&SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for entity in entities {
        entity.advance_tick_count();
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

fn shared(allay: &Arc<AllayEntity>) -> SharedEntity {
    Arc::<AllayEntity>::clone(allay)
}

/// Edge length of the box [`items_near`] searches.
const ITEM_SEARCH_SIZE: f64 = 16.0;

/// The live item entities within [`ITEM_SEARCH_SIZE`] around `center`.
fn items_near(world: &World, center: DVec3) -> Vec<Arc<dyn Entity>> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(center, ITEM_SEARCH_SIZE, ITEM_SEARCH_SIZE, ITEM_SEARCH_SIZE),
        |entity| entity.downcast_ref::<ItemEntity>().is_some() && !entity.is_removed(),
    )
}

/// Drops `item` at `position` with no pickup delay.
fn drop_item(world: &Arc<World>, position: DVec3, item: ItemStack) -> Arc<ItemEntity> {
    let entity = Arc::new(ItemEntity::with_item_and_velocity(
        &vanilla_entities::ITEM,
        next_entity_id(),
        position,
        item,
        DVec3::ZERO,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ItemEntity>::clone(&entity))
        .expect("the item attaches to the loaded chunk");
    entity
}

fn save(allay: &AllayEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    allay.save_additional(&mut nbt);
    nbt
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
