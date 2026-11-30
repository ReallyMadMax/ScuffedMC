//! Sniffer states, digging, breeding, temptation and saving.

mod breeding;
mod digging;
mod state;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, WorldAabb};

use super::SnifferEntity;
use crate::behavior::init_behaviors;
use crate::entity::{
    AgeableMob, Entity, EntitySpawnReason, Mob, SharedEntity, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const FLOOR_Y: i32 = 63;
/// The field spans this many chunks out from chunk (0, 0) in every direction.
const FIELD_CHUNK_RADIUS: i32 = 1;
/// The field's block range on both horizontal axes, inclusive.
const FIELD_MIN: i32 = -16 * FIELD_CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (FIELD_CHUNK_RADIUS + 1) - 1;
/// How deep the floor goes, so random positions below it surface on top.
const FLOOR_DEPTH: i32 = 4;

/// A loaded field of `floor` blocks whose top is at [`FLOOR_Y`].
fn field(key: &'static str, floor: BlockRef) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -FIELD_CHUNK_RADIUS..=FIELD_CHUNK_RADIUS {
        for chunk_z in -FIELD_CHUNK_RADIUS..=FIELD_CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    fill_floor(world, floor);
    fixture
}

/// Replaces every floor block with `floor`.
fn fill_floor(world: &Arc<World>, floor: BlockRef) {
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            for y in FLOOR_Y - FLOOR_DEPTH..=FLOOR_Y {
                assert!(world.set_block(
                    BlockPos::new(x, y, z),
                    floor.default_state(),
                    UpdateFlags::UPDATE_CLIENTS
                ));
            }
        }
    }
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

/// Spawns an adult sniffer facing south (+Z), as natural spawning would without a
/// baby roll.
fn spawn_sniffer(world: &Arc<World>, position: DVec3) -> Arc<SnifferEntity> {
    let sniffer = Arc::new(SnifferEntity::new(
        &vanilla_entities::SNIFFER,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    let difficulty = world.get_current_difficulty_at(sniffer.block_position());
    let _ = sniffer.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    AgeableMob::set_age(sniffer.as_ref(), 0);
    sniffer.snap_to(position, 0.0, 0.0);
    sniffer.set_on_ground(true);
    world
        .try_add_entity(Arc::<SnifferEntity>::clone(&sniffer))
        .expect("the sniffer attaches to the loaded chunk");
    sniffer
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

/// Advances the clock and ticks `sniffers` once, as the world's entity tick does.
fn tick(world: &World, sniffers: &[&Arc<SnifferEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for sniffer in sniffers {
        sniffer.advance_tick_count();
        Arc::<SnifferEntity>::clone(sniffer).tick();
    }
}

/// Ticks `sniffers` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    sniffers: &[&Arc<SnifferEntity>],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, sniffers);
        done()
    })
}

fn entities_of_type(world: &World, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    let (min, max) = (f64::from(FIELD_MIN), f64::from(FIELD_MAX + 1));
    world.get_entities_in_aabb_matching(
        &WorldAabb::new(
            min,
            f64::from(FLOOR_Y - FLOOR_DEPTH),
            min,
            max,
            f64::from(FLOOR_Y + 8),
            max,
        ),
        |entity| entity.entity_type() == entity_type,
    )
}
