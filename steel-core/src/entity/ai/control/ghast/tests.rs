use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_blocks};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::GhastMoveControl;
use crate::behavior::init_behaviors;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::control::test_flyer::TestFlyer;
use crate::entity::{Entity, LivingEntity, Mob};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

const START: DVec3 = DVec3::new(8.0, 100.0, 8.0);
/// The wanted position, a little east of [`START`] and inside the same chunks.
const WANTED: DVec3 = DVec3::new(14.0, 100.0, 8.0);
const SPEED_MODIFIER: f64 = 1.0;
/// Vanilla `GhastMoveControl` pushes by this many times the flying speed.
const PUSH_SPEED_SCALE: f64 = 5.0 / 3.0;

fn sky(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    for x in -1..=1 {
        for z in -1..=1 {
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(x, z));
        }
    }
    fixture
}

fn flyer(fixture: &TestWorld) -> Arc<TestFlyer> {
    let mob = TestFlyer::new(START, Arc::downgrade(&fixture.world));
    mob.set_wanted_position(WANTED, SPEED_MODIFIER);
    mob
}

fn push(mob: &TestFlyer) -> DVec3 {
    let flying_speed = mob
        .attributes()
        .lock()
        .required_value(vanilla_attributes::FLYING_SPEED);
    (WANTED - START).normalize() * flying_speed * PUSH_SPEED_SCALE
}

fn operation(mob: &TestFlyer) -> MoveControlOperation {
    mob.mob_base().controls().lock().move_control.operation()
}

#[test]
fn pushes_towards_a_reachable_position_then_waits_a_few_ticks() {
    let fixture = sky("ghast_move_control_push");
    let mob = flyer(&fixture);
    let mut control = GhastMoveControl::new(true);

    control.tick(mob.as_ref(), false);

    assert!(
        mob.velocity().distance(push(&mob)) < 1.0e-9,
        "{}",
        mob.velocity()
    );
    assert_eq!(operation(&mob), MoveControlOperation::MoveTo);
    control.tick(mob.as_ref(), false);
    assert!(
        mob.velocity().distance(push(&mob)) < 1.0e-9,
        "the next push waits at least two ticks"
    );
}

#[test]
fn a_wall_in_the_way_makes_it_wait() {
    let fixture = sky("ghast_move_control_wall");
    for y in 95..=110 {
        for z in 0..=16 {
            fixture.world.set_block(
                BlockPos::new(11, y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            );
        }
    }
    let mob = flyer(&fixture);

    GhastMoveControl::new(false).tick(mob.as_ref(), false);

    assert_eq!(mob.velocity(), DVec3::ZERO);
    assert_eq!(operation(&mob), MoveControlOperation::Wait);
}

/// Whether a careless and a careful ghast still move to [`WANTED`] with `block` placed
/// next to the destination.
fn moves_next_to(key: &'static str, block: BlockRef) -> (bool, bool) {
    let fixture = sky(key);
    fixture.world.set_block(
        BlockPos::new(17, 100, 8),
        block.default_state(),
        UpdateFlags::UPDATE_CLIENTS,
    );
    let moves = |careful| {
        let mob = flyer(&fixture);
        GhastMoveControl::new(careful).tick(mob.as_ref(), false);
        operation(&mob) == MoveControlOperation::MoveTo
    };
    (moves(false), moves(true))
}

#[test]
fn careful_ghasts_avoid_destinations_near_avoided_or_solid_blocks() {
    assert_eq!(
        moves_next_to("ghast_move_control_avoided", &vanilla_blocks::WITHER_ROSE),
        (true, false),
        "wither roses are in `happy_ghast_avoids`"
    );
    assert_eq!(
        moves_next_to("ghast_move_control_solid", &vanilla_blocks::MAGMA_BLOCK),
        (true, false),
        "careful ghasts keep a block of clearance from anything solid"
    );
    assert_eq!(
        moves_next_to("ghast_move_control_harmless", &vanilla_blocks::POPPY),
        (true, true),
        "harmless blocks without collision are fine"
    );
}

#[test]
fn stopping_halts_in_place() {
    let fixture = sky("ghast_move_control_stop");
    let mob = flyer(&fixture);
    mob.set_velocity(DVec3::new(0.3, 0.0, 0.0));

    GhastMoveControl::new(true).tick(mob.as_ref(), true);

    assert_eq!(mob.velocity(), DVec3::ZERO);
    assert_eq!(operation(&mob), MoveControlOperation::Wait);
}
