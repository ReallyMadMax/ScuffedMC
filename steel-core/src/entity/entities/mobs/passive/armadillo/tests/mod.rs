//! Armadillo rolling up, scutes, brushing, breeding, spawning and saving.

mod brain;
mod core;
mod interaction;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as BorrowedNbtCompoundView, read_compound};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::ArmadilloEntity;
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::chunk::light::{LightSection, LightSectionData};
use crate::chunk::status::ChunkStatus;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, dropped_items, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::{LevelReader as _, World};

const FLOOR_Y: i32 = 63;
/// The field spans this many chunks out from chunk (0, 0) in every direction.
const FIELD_CHUNK_RADIUS: i32 = 1;
/// The field's block range on both horizontal axes, inclusive.
const FIELD_MIN: i32 = -16 * FIELD_CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (FIELD_CHUNK_RADIUS + 1) - 1;
/// The stone wall around the field is this tall, too tall for an armadillo to step up.
const WALL_HEIGHT: i32 = 2;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A loaded grass field whose top is at [`FLOOR_Y`], walled in along its edges so no
/// armadillo reaches an unloaded chunk.
fn field(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -FIELD_CHUNK_RADIUS..=FIELD_CHUNK_RADIUS {
        for chunk_z in -FIELD_CHUNK_RADIUS..=FIELD_CHUNK_RADIUS {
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
                        vanilla_blocks::STONE.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }
    fixture
}

/// Puts out the sky light of the section holding `pos`.
fn darken(world: &Arc<World>, pos: BlockPos) {
    let holder = world
        .chunk_map
        .chunks
        .read_sync(&ChunkPos::from_block_pos(pos), |_, holder| {
            Arc::clone(holder)
        })
        .unwrap_or_else(|| panic!("the chunk is loaded"));
    let Some(chunk) = holder.try_chunk(ChunkStatus::Empty) else {
        panic!("the chunk is available");
    };
    {
        let mut light = chunk.light_mut();
        let Some(section) = light.sky.section_mut(pos.y() >> 4) else {
            panic!("the section has light");
        };
        *section = LightSection::visible(LightSectionData::homogeneous(0));
    }
    assert_eq!(world.raw_brightness(pos, 0), 0, "{pos:?} is dark");
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

/// Adds an adult armadillo standing at `position`.
fn spawn_armadillo(world: &Arc<World>, position: DVec3) -> Arc<ArmadilloEntity> {
    let armadillo = Arc::new(ArmadilloEntity::new(
        &vanilla_entities::ARMADILLO,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    armadillo.set_on_ground(true);
    world
        .try_add_entity(Arc::<ArmadilloEntity>::clone(&armadillo))
        .expect("the armadillo attaches to the loaded chunk");
    armadillo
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

/// Advances the clock and ticks `armadillos` once, as the world's entity tick does.
fn tick(world: &World, armadillos: &[&Arc<ArmadilloEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for armadillo in armadillos {
        armadillo.advance_tick_count();
        Arc::<ArmadilloEntity>::clone(armadillo).tick();
    }
}

/// Ticks `armadillos` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    armadillos: &[&Arc<ArmadilloEntity>],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, armadillos);
        done()
    })
}

/// The stacks of the item entities near `center`.
fn items_near(world: &World, center: DVec3) -> Vec<ItemStack> {
    dropped_items(world, center)
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .map(ItemEntity::get_item)
        .collect()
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
