//! Camels: sitting and standing, two riders, dashing, cactus breeding and saving.

mod behavior;
mod husk;
mod riding;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::CamelEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The sand floor's top layer; camels stand one block above it.
const FLOOR_Y: i32 = 63;
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
const WALL_HEIGHT: i32 = 4;
/// The game time the fixture starts at.
const START_TIME: i64 = 100;

/// A loaded, glass-walled sand field whose top is at [`FLOOR_Y`].
fn desert(key: &'static str) -> TestWorld {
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
                vanilla_blocks::SAND.default_state(),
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
    // Vanilla camel poses count from the game time, which a sit at tick zero cannot
    // tell from standing.
    advance_test_game_time_to(world, START_TIME);
    fixture
}

fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

fn spawn_camel(world: &Arc<World>, position: DVec3) -> Arc<CamelEntity> {
    let camel = Arc::new(CamelEntity::new(
        &vanilla_entities::CAMEL,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CamelEntity>::clone(&camel))
        .expect("the camel attaches to the loaded chunk");
    camel
}

fn shared(camel: &Arc<CamelEntity>) -> SharedEntity {
    Arc::<CamelEntity>::clone(camel)
}

/// Advances the clock once and ticks every mob.
fn tick(world: &World, mobs: &[SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for mob in mobs {
        mob.advance_tick_count();
        Arc::clone(mob).tick();
    }
}

fn tick_until(
    world: &World,
    mobs: &[SharedEntity],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, mobs);
        done()
    })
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

fn interact(player: &Player, camel: &CamelEntity) -> InteractionResult {
    player.interact_on(camel, InteractionHand::MainHand, DVec3::ZERO)
}

fn save(camel: &CamelEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    LivingEntity::save_persistent_living_data(camel, &mut nbt);
    camel.save_additional(&mut nbt);
    nbt
}

fn reload(world: &Arc<World>, nbt: &NbtCompound) -> Arc<CamelEntity> {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    let camel = spawn_camel(world, on_floor(6, 6));
    LivingEntity::load_persistent_living_data(camel.as_ref(), (&borrowed).into());
    camel.load_additional((&borrowed).into());
    camel
}
