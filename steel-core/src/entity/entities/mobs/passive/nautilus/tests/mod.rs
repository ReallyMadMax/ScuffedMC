//! Nautilus taming, riding and dashing, breeding, combat, air, saving and spawning.

mod breeding;
mod combat;
mod menu;
mod riding;
mod saving;
mod spawning;
mod taming;
mod zombie;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as BorrowedNbtCompoundView, read_compound};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::NautilusEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::{
    Entity, LivingEntity, SharedEntity, TamableAnimal as _, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The sea floor; water fills `FLOOR_Y + 1..=WATER_TOP_Y`.
const FLOOR_Y: i32 = 30;
const WATER_TOP_Y: i32 = 45;
/// The sea spans this many chunks out from chunk (0, 0) in every direction.
const CHUNK_RADIUS: i32 = 1;
/// Deep in the sea in chunk (0, 0), clear of its walls.
const IN_WATER: DVec3 = DVec3::new(8.5, 36.0, 8.5);
/// Generous tick budget for AI tests.
const MAX_AI_TICKS: usize = 2400;
/// Attempts after which feeding has tamed a nautilus but for a one in 10^35 chance.
const MAX_TAMING_ATTEMPTS: usize = 200;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    init_block_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_NONE));
}

/// Loaded chunks of sea over a stone floor, walled in one block inside the loaded edge.
fn sea(key: &'static str) -> TestWorld {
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
            for y in FLOOR_Y + 1..=WATER_TOP_Y + 1 {
                let block = if is_wall {
                    &vanilla_blocks::STONE
                } else if y <= WATER_TOP_Y {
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

/// Adds an adult nautilus at `position`.
fn nautilus(world: &Arc<World>, position: DVec3) -> Arc<NautilusEntity> {
    let nautilus = Arc::new(NautilusEntity::new(
        &vanilla_entities::NAUTILUS,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<NautilusEntity>::clone(&nautilus))
        .expect("the nautilus attaches to the loaded chunk");
    nautilus.refresh_fluid_contact();
    nautilus
}

/// Adds an adult nautilus `owner` has tamed.
fn tame_nautilus(world: &Arc<World>, position: DVec3, owner: &Player) -> Arc<NautilusEntity> {
    let nautilus = nautilus(world, position);
    nautilus.tame(owner);
    nautilus
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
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

fn stack(item: ItemRef, count: i32) -> ItemStack {
    ItemStack::new(item).copy_with_count(count)
}

/// Right-clicks `nautilus` with the main hand.
fn interact(player: &Player, nautilus: &NautilusEntity) -> InteractionResult {
    player.interact_on(nautilus, InteractionHand::MainHand, DVec3::ZERO)
}

fn shared(nautilus: &Arc<NautilusEntity>) -> SharedEntity {
    Arc::<NautilusEntity>::clone(nautilus)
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
