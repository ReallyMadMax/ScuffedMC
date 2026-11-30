//! Tests for `LongJumpToRandomPos` and `LongJumpMidJump`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_data::EntityPose;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::value_providers::UniformIntProvider;
use steel_utils::{BlockPos, ChunkPos};

use super::{BrainFixture, TestBrainMob};
use crate::behavior::init_behaviors;
use crate::entity::Entity;
use crate::entity::ai::brain::behavior::{
    BehaviorControl, BehaviorStatus, LongJumpMidJump, LongJumpToRandomPos,
};
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::brain::{ActivityData, BrainProvider};
use crate::test_support::insert_ready_full_chunk;
use crate::world::World;

const FLOOR_Y: i32 = 63;
const TIME_BETWEEN_LONG_JUMPS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 100,
    max_inclusive: 140,
};
/// Vanilla `FrogAi.MAX_JUMP_VELOCITY_MULTIPLIER`.
const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 3.571_428_8;
/// Ticks `LongJumpToRandomPos` waits between choosing a jump and leaping.
const PREPARE_JUMP_TICKS: usize = 40;

static MEMORIES: [MemoryKey; 5] = [
    memory::LOOK_TARGET.key(),
    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
    memory::LONG_JUMP_MID_JUMP.key(),
    memory::CANT_REACH_WALK_TARGET_SINCE.key(),
    memory::PATH.key(),
];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&MEMORIES, &[], Vec::<ActivityData<_>>::new);

fn set(world: &Arc<World>, pos: BlockPos, state: steel_utils::BlockStateId) {
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_ALL));
}

/// A stone floor with the mob standing at its center.
fn fixture_with_pillar(key: &'static str) -> BrainFixture {
    steel_registry::init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::with_type(key, &PROVIDER, &vanilla_entities::FROG);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(
                world,
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
            );
        }
    }
    assert!(
        fixture
            .mob
            .try_set_position(BlockPos::new(8, FLOOR_Y + 1, 8).get_bottom_center())
            .is_ok()
    );
    fixture.mob.set_on_ground(true);
    fixture
}

fn jump_sound(_body: &TestBrainMob) -> SoundEventRef {
    &sound_events::ENTITY_FROG_LONG_JUMP
}

const PILLAR_TOP: BlockPos = BlockPos::new(11, FLOOR_Y + 3, 8);

/// Only accepts the top of the pillar, which walking cannot reach.
fn pillar_top(_body: &TestBrainMob, pos: BlockPos) -> bool {
    pos == PILLAR_TOP
}

fn nowhere(_body: &TestBrainMob, _pos: BlockPos) -> bool {
    false
}

#[test]
fn long_jump_leaps_to_an_unreachable_landing_spot_after_preparing() {
    let fixture = fixture_with_pillar("brain_long_jump_leap");
    for height in 1..=2 {
        set(
            fixture.world(),
            BlockPos::new(11, FLOOR_Y + height, 8),
            vanilla_blocks::STONE.default_state(),
        );
    }
    let mut jump = LongJumpToRandomPos::new(
        TIME_BETWEEN_LONG_JUMPS,
        2,
        4,
        MAX_JUMP_VELOCITY_MULTIPLIER,
        jump_sound,
        pillar_top,
    );

    assert!(jump.try_start(&fixture.ctx()));
    jump.tick_or_stop(&fixture.ctx());
    assert!(
        fixture
            .brain()
            .is_memory_value(&memory::LOOK_TARGET, |target| {
                target.current_block_position() == PILLAR_TOP
            }),
        "it looks at the chosen landing spot"
    );
    assert_eq!(fixture.mob.velocity(), DVec3::ZERO, "it prepares first");

    for _ in 0..PREPARE_JUMP_TICKS {
        fixture.advance_time();
        jump.tick_or_stop(&fixture.ctx());
    }

    let velocity = fixture.mob.velocity();
    assert!(
        velocity.x > 0.0 && velocity.y > 0.0,
        "{velocity:?} leaps east and up"
    );
    assert_eq!(
        fixture.brain().get_memory(&memory::LONG_JUMP_MID_JUMP),
        Some(true)
    );
}

#[test]
fn long_jump_gives_up_and_cools_down_without_a_landing_spot() {
    let fixture = fixture_with_pillar("brain_long_jump_give_up");
    let mut jump = LongJumpToRandomPos::new(
        TIME_BETWEEN_LONG_JUMPS,
        2,
        4,
        MAX_JUMP_VELOCITY_MULTIPLIER,
        jump_sound,
        nowhere,
    );

    assert!(jump.try_start(&fixture.ctx()));
    jump.tick_or_stop(&fixture.ctx());
    jump.tick_or_stop(&fixture.ctx());

    assert_eq!(status(&jump), BehaviorStatus::Stopped);
    let cooldown = fixture
        .brain()
        .get_memory(&memory::LONG_JUMP_COOLDOWN_TICKS)
        .expect("a failed search cools down");
    assert!(
        (TIME_BETWEEN_LONG_JUMPS.min_inclusive / 2..=TIME_BETWEEN_LONG_JUMPS.max_inclusive / 2)
            .contains(&cooldown)
    );
}

#[test]
fn long_jump_cannot_start_off_the_ground() {
    let fixture = fixture_with_pillar("brain_long_jump_airborne");
    fixture.mob.set_on_ground(false);
    let mut jump = LongJumpToRandomPos::new(
        TIME_BETWEEN_LONG_JUMPS,
        2,
        4,
        MAX_JUMP_VELOCITY_MULTIPLIER,
        jump_sound,
        pillar_top,
    );

    assert!(!jump.try_start(&fixture.ctx()));
    assert!(
        fixture
            .brain()
            .has_memory_value(&memory::LONG_JUMP_COOLDOWN_TICKS)
    );
}

#[test]
fn mid_jump_lands_standing_and_starts_the_cooldown() {
    let fixture = fixture_with_pillar("brain_long_jump_mid_jump");
    let brain = fixture.brain();
    brain.set_memory(&memory::LONG_JUMP_MID_JUMP, true);
    fixture.mob.set_on_ground(false);
    fixture.mob.set_velocity(DVec3::new(1.0, 0.5, 1.0));
    let mut mid_jump =
        LongJumpMidJump::new(TIME_BETWEEN_LONG_JUMPS, &sound_events::ENTITY_FROG_STEP);

    assert!(mid_jump.try_start(&fixture.ctx()));
    assert_eq!(fixture.mob.pose(), EntityPose::LongJumping);
    mid_jump.tick_or_stop(&fixture.ctx());
    assert_eq!(status(&mid_jump), BehaviorStatus::Running, "still airborne");

    fixture.mob.set_on_ground(true);
    mid_jump.tick_or_stop(&fixture.ctx());

    assert_eq!(status(&mid_jump), BehaviorStatus::Stopped);
    assert_eq!(fixture.mob.pose(), EntityPose::Standing);
    assert!(!brain.has_memory_value(&memory::LONG_JUMP_MID_JUMP));
    let cooldown = brain
        .get_memory(&memory::LONG_JUMP_COOLDOWN_TICKS)
        .expect("landing starts the cooldown");
    assert!(
        (TIME_BETWEEN_LONG_JUMPS.min_inclusive..=TIME_BETWEEN_LONG_JUMPS.max_inclusive)
            .contains(&cooldown)
    );
    let velocity = fixture.mob.velocity();
    assert!(
        (velocity.x - f64::from(0.1_f32)).abs() < 1.0e-9,
        "landing keeps a tenth of the horizontal speed: {velocity:?}"
    );
}

fn status(behavior: &impl BehaviorControl<TestBrainMob>) -> BehaviorStatus {
    behavior.status()
}
