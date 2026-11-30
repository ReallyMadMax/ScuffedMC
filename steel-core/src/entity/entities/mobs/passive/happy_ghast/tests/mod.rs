//! Happy ghast growth, harness, riding, flight, saving and leashing.

mod flight;
mod growth;
mod harness;
mod leash;
mod riding;
mod saving;
mod tempt;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::ChunkPos;
use steel_utils::types::InteractionHand;

use super::HappyGhastEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::entity::{AgeableMob, Entity, Mob, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The sky spans this many chunks out from chunk (0, 0) in every direction.
const SKY_CHUNK_RADIUS: i32 = 1;
/// Where ghasts float in tests, far above the empty test terrain.
const SKY: DVec3 = DVec3::new(8.5, 100.0, 8.5);

/// Loaded chunks of open air around chunk (0, 0).
fn sky(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    for chunk_x in -SKY_CHUNK_RADIUS..=SKY_CHUNK_RADIUS {
        for chunk_z in -SKY_CHUNK_RADIUS..=SKY_CHUNK_RADIUS {
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    fixture
}

/// Spawns a happy ghast, a ghastling when `baby` is set.
fn spawn_ghast(world: &Arc<World>, position: DVec3, baby: bool) -> Arc<HappyGhastEntity> {
    let ghast = Arc::new(HappyGhastEntity::new(
        &vanilla_entities::HAPPY_GHAST,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    if baby {
        ghast.set_baby(true);
    }
    world
        .try_add_entity(Arc::<HappyGhastEntity>::clone(&ghast))
        .expect("the ghast attaches to the loaded chunk");
    ghast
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

/// Right-clicks `ghast` with the main hand, as the player's entity interaction does.
fn interact(player: &Player, ghast: &HappyGhastEntity) -> InteractionResult {
    player.interact_on(ghast, InteractionHand::MainHand, DVec3::ZERO)
}

/// Advances the clock and ticks `ghast` once, as the world's entity tick does.
fn tick(world: &World, ghast: &Arc<HappyGhastEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    ghast.advance_tick_count();
    Arc::<HappyGhastEntity>::clone(ghast).tick();
}

fn is_baby(ghast: &HappyGhastEntity) -> bool {
    AgeableMob::is_baby(ghast)
}

/// The priorities of `ghast`'s goals: vanilla `registerGoals` gives adults a float,
/// a tempt and a random float goal.
fn goal_priorities(ghast: &HappyGhastEntity) -> Vec<i32> {
    ghast
        .mob_base()
        .goal_selector()
        .lock()
        .available_goal_priorities()
}

const ADULT_GOAL_PRIORITIES: [i32; 3] = [3, 4, 5];
