//! Tests for the panic, temptation, cooldown, croak and land/water behaviors.

use std::ops::Range;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos};

use super::{BrainFixture, TestBrainMob};
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::behavior::{
    AnimalPanic, BehaviorBuilder, BehaviorControl, BehaviorStatus, BlockPosTracker,
    CountDownCooldownTicks, Croak, FollowTemptation, RandomStroll, TryFindLand,
    TryFindLandNearLiquid, TryLaySpawnOnFluidNearLand,
};
use crate::entity::ai::brain::memory::{self, MemoryKey, PlayerHandle, WalkTarget};
use crate::entity::ai::brain::{ActivityData, BrainProvider};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::{Entity, LivingEntity, Mob, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{TestPlayerBuilder, insert_ready_full_chunk};
use crate::world::World;

const FLOOR_Y: i32 = 63;
/// How deep the stone floor goes, so random positions below it surface on top.
const FLOOR_DEPTH: i32 = 6;
const PANIC_RETRY_TICKS: usize = 20;

static MEMORIES: [MemoryKey; 13] = [
    memory::WALK_TARGET.key(),
    memory::LOOK_TARGET.key(),
    memory::ATTACK_TARGET.key(),
    memory::IS_PANICKING.key(),
    memory::HURT_BY.key(),
    memory::TEMPTING_PLAYER.key(),
    memory::TEMPTATION_COOLDOWN_TICKS.key(),
    memory::BREED_TARGET.key(),
    memory::IS_PREGNANT.key(),
    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
    memory::CANT_REACH_WALK_TARGET_SINCE.key(),
    memory::PATH.key(),
    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&MEMORIES, &[], Vec::<ActivityData<_>>::new);

/// A loaded chunk with a stone floor at [`FLOOR_Y`] and the mob standing on it.
fn fixture_on_floor(key: &'static str) -> BrainFixture {
    steel_registry::init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::with_type(key, &PROVIDER, &vanilla_entities::FROG);
    insert_ready_full_chunk(fixture.world(), ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            for y in FLOOR_Y - FLOOR_DEPTH..=FLOOR_Y {
                set(
                    fixture.world(),
                    BlockPos::new(x, y, z),
                    vanilla_blocks::STONE.default_state(),
                );
            }
        }
    }
    fixture.mob.set_on_ground(true);
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_ALL));
}

/// Replaces the floor in `x_range` × `z_range` with water one block deep.
fn dig_pool(world: &Arc<World>, x_range: Range<i32>, z_range: Range<i32>) {
    for x in x_range {
        for z in z_range.clone() {
            set(
                world,
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::WATER.default_state(),
            );
        }
    }
}

fn walk_target_block(fixture: &BrainFixture) -> Option<BlockPos> {
    fixture
        .brain()
        .get_memory(&memory::WALK_TARGET)
        .map(|target| target.target().current_block_position())
}

#[test]
fn count_down_cooldown_ticks_erases_the_memory_once_it_reaches_zero() {
    let fixture = fixture_on_floor("brain_count_down_cooldown");
    let brain = fixture.brain();
    let mut behavior = CountDownCooldownTicks::new(&memory::TEMPTATION_COOLDOWN_TICKS);
    brain.set_memory(&memory::TEMPTATION_COOLDOWN_TICKS, 2);

    assert!(behavior.try_start(&fixture.ctx()));
    behavior.tick_or_stop(&fixture.ctx());
    assert_eq!(
        brain.get_memory(&memory::TEMPTATION_COOLDOWN_TICKS),
        Some(1)
    );
    behavior.tick_or_stop(&fixture.ctx());
    assert_eq!(
        brain.get_memory(&memory::TEMPTATION_COOLDOWN_TICKS),
        Some(0)
    );
    behavior.tick_or_stop(&fixture.ctx());

    assert_eq!(status(&behavior), BehaviorStatus::Stopped);
    assert!(!brain.has_memory_value(&memory::TEMPTATION_COOLDOWN_TICKS));
}

#[test]
fn count_down_cooldown_ticks_never_times_out() {
    const LONG_COOLDOWN: i32 = 200;
    let fixture = fixture_on_floor("brain_count_down_no_timeout");
    let brain = fixture.brain();
    let mut behavior = CountDownCooldownTicks::new(&memory::TEMPTATION_COOLDOWN_TICKS);
    brain.set_memory(&memory::TEMPTATION_COOLDOWN_TICKS, LONG_COOLDOWN);
    assert!(behavior.try_start(&fixture.ctx()));

    for _ in 0..LONG_COOLDOWN - 1 {
        fixture.advance_time();
        behavior.tick_or_stop(&fixture.ctx());
    }

    assert_eq!(status(&behavior), BehaviorStatus::Running);
    assert_eq!(
        brain.get_memory(&memory::TEMPTATION_COOLDOWN_TICKS),
        Some(1)
    );
}

#[test]
fn animal_panic_starts_after_panic_damage_and_runs_somewhere() {
    let fixture = fixture_on_floor("brain_animal_panic");
    let brain = fixture.brain();
    let mut panic = AnimalPanic::new(2.0);
    assert!(!panic.try_start(&fixture.ctx()), "nothing hurt it yet");

    fixture.mob.set_health(10.0);
    assert!(fixture.mob.hurt(
        fixture.world(),
        &DamageSource::environment(&vanilla_damage_types::CACTUS),
        1.0,
    ));
    let source = fixture
        .mob
        .last_damage_source()
        .expect("the hit is remembered");
    brain.set_memory(&memory::HURT_BY, source);

    assert!(panic.try_start(&fixture.ctx()));
    assert_eq!(brain.get_memory(&memory::IS_PANICKING), Some(true));
    // Each tick with idle navigation retries a random flee position.
    let flees = (0..PANIC_RETRY_TICKS).any(|_| {
        panic.tick_or_stop(&fixture.ctx());
        brain.has_memory_value(&memory::WALK_TARGET)
    });
    assert!(flees, "idle navigation picks a place to flee to");
}

#[test]
fn animal_panic_ignores_damage_that_does_not_cause_panic() {
    let fixture = fixture_on_floor("brain_animal_panic_ignored");
    let mut panic = AnimalPanic::new(2.0);
    fixture.mob.set_health(10.0);
    assert!(fixture.mob.hurt(
        fixture.world(),
        &DamageSource::environment(&vanilla_damage_types::STARVE),
        1.0,
    ));
    let source = fixture
        .mob
        .last_damage_source()
        .expect("the hit is remembered");
    fixture.brain().set_memory(&memory::HURT_BY, source);

    assert!(!panic.try_start(&fixture.ctx()));
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Tempter", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn follow_temptation_walks_to_the_player_then_cools_down() {
    let fixture = fixture_on_floor("brain_follow_temptation");
    let brain = fixture.brain();
    let player = spawn_player(fixture.world(), fixture.mob.position() + 5.0 * DVec3::X);
    let mut follow = FollowTemptation::<TestBrainMob>::new(|_| 1.25);
    brain.set_memory(
        &memory::TEMPTING_PLAYER,
        PlayerHandle::new(Arc::clone(&player)),
    );

    assert!(follow.try_start(&fixture.ctx()));
    follow.tick_or_stop(&fixture.ctx());
    assert_eq!(walk_target_block(&fixture), Some(player.block_position()));
    assert!(brain.has_memory_value(&memory::LOOK_TARGET));

    assert!(
        player
            .try_set_position(fixture.mob.position() + DVec3::X)
            .is_ok()
    );
    follow.tick_or_stop(&fixture.ctx());
    assert_eq!(walk_target_block(&fixture), None, "close enough to stop");

    brain.erase_memory(&memory::TEMPTING_PLAYER);
    follow.tick_or_stop(&fixture.ctx());
    assert_eq!(status(&follow), BehaviorStatus::Stopped);
    assert_eq!(
        brain.get_memory(&memory::TEMPTATION_COOLDOWN_TICKS),
        Some(100)
    );
}

#[test]
fn croak_holds_the_croaking_pose_for_sixty_ticks() {
    const CROAK_TICKS: usize = 60;
    let fixture = fixture_on_floor("brain_croak");
    let mut croak = Croak::new();

    assert!(croak.try_start(&fixture.ctx()));
    assert_eq!(fixture.mob.pose(), EntityPose::Croaking);
    for _ in 0..CROAK_TICKS {
        fixture.advance_time();
        croak.tick_or_stop(&fixture.ctx());
        assert_eq!(status(&croak), BehaviorStatus::Running);
    }
    croak.tick_or_stop(&fixture.ctx());

    assert_eq!(status(&croak), BehaviorStatus::Stopped);
    assert_eq!(fixture.mob.pose(), EntityPose::Standing);
}

#[test]
fn croak_needs_a_standing_pose() {
    let fixture = fixture_on_floor("brain_croak_pose");
    fixture.mob.set_pose(EntityPose::LongJumping);

    assert!(!Croak::new().try_start(&fixture.ctx()));
}

#[test]
fn trigger_if_starts_only_while_its_predicate_holds() {
    let fixture = fixture_on_floor("brain_trigger_if");
    let mut on_ground = BehaviorBuilder::trigger_if(|body: &TestBrainMob| body.on_ground());

    assert!(on_ground.try_start(&fixture.ctx()));
    on_ground.tick_or_stop(&fixture.ctx());
    fixture.mob.set_on_ground(false);
    assert!(!on_ground.try_start(&fixture.ctx()));
}

#[test]
fn try_find_land_walks_out_of_water_to_standable_ground() {
    let fixture = fixture_on_floor("brain_try_find_land");
    let world = fixture.world();
    dig_pool(world, 6..11, 6..11);
    let mob_pos = BlockPos::new(8, FLOOR_Y, 8);
    assert!(
        fixture
            .mob
            .try_set_position(mob_pos.get_bottom_center())
            .is_ok()
    );
    let mut find_land = TryFindLand::create::<TestBrainMob>(6, 1.0);

    assert!(find_land.try_start(&fixture.ctx()));

    let target = walk_target_block(&fixture).expect("land is in range");
    assert!(world.get_block_state(target).is_air());
    assert_eq!(
        target.y(),
        FLOOR_Y + 1,
        "it stands on the floor next to the pool"
    );
    assert!(
        !(6..11).contains(&target.x()) || !(6..11).contains(&target.z()),
        "{target:?} must be outside the pool"
    );
}

#[test]
fn try_find_land_only_runs_in_water() {
    let fixture = fixture_on_floor("brain_try_find_land_dry");
    assert!(
        fixture
            .mob
            .try_set_position(BlockPos::new(8, FLOOR_Y + 1, 8).get_bottom_center())
            .is_ok()
    );

    assert!(!TryFindLand::create::<TestBrainMob>(6, 1.0).try_start(&fixture.ctx()));
}

#[test]
fn try_find_land_near_liquid_walks_to_the_shore() {
    let fixture = fixture_on_floor("brain_try_find_land_near_liquid");
    let world = fixture.world();
    dig_pool(world, 10..13, 0..16);
    assert!(
        fixture
            .mob
            .try_set_position(BlockPos::new(4, FLOOR_Y + 1, 8).get_bottom_center())
            .is_ok()
    );
    let mut find_shore = TryFindLandNearLiquid::create::<TestBrainMob>(
        8,
        1.0,
        FluidTag::FROG_TRIES_TO_FIND_LAND_NEAR,
    );

    assert!(find_shore.try_start(&fixture.ctx()));

    let target = walk_target_block(&fixture).expect("the shore is in range");
    assert_eq!(
        (target.x(), target.y()),
        (9, FLOOR_Y + 1),
        "the dry block beside the water"
    );
}

#[test]
fn try_lay_spawn_places_frogspawn_on_adjacent_water() {
    let fixture = fixture_on_floor("brain_try_lay_spawn");
    let world = fixture.world();
    dig_pool(world, 9..10, 8..9);
    let mob_pos = BlockPos::new(8, FLOOR_Y + 1, 8);
    assert!(
        fixture
            .mob
            .try_set_position(mob_pos.get_bottom_center())
            .is_ok()
    );
    let brain = fixture.brain();
    brain.set_memory(&memory::IS_PREGNANT, ());
    brain.set_memory(
        &memory::WALK_TARGET,
        WalkTarget::new(BlockPosTracker::new(mob_pos).into(), 1.0, 0),
    );
    let mut lay_spawn =
        TryLaySpawnOnFluidNearLand::create::<TestBrainMob>(&vanilla_blocks::FROGSPAWN);

    assert!(lay_spawn.try_start(&fixture.ctx()));

    assert_eq!(
        world
            .get_block_state(BlockPos::new(9, FLOOR_Y + 1, 8))
            .get_block(),
        &vanilla_blocks::FROGSPAWN
    );
    assert!(!brain.has_memory_value(&memory::IS_PREGNANT));
}

#[test]
fn random_swim_picks_a_target_in_water() {
    let fixture = fixture_on_floor("brain_random_swim");
    let world = fixture.world();
    for x in 0..16 {
        for z in 0..16 {
            for y in FLOOR_Y + 1..FLOOR_Y + 12 {
                set(
                    world,
                    BlockPos::new(x, y, z),
                    vanilla_blocks::WATER.default_state(),
                );
            }
        }
    }
    let mob_pos = BlockPos::new(8, FLOOR_Y + 1, 8);
    assert!(
        fixture
            .mob
            .try_set_position(mob_pos.get_bottom_center())
            .is_ok()
    );
    fixture.mob.refresh_fluid_contact();
    // Swim like a water animal, whose random positions may lie anywhere in water.
    fixture.mob.set_pathfinding_malus(PathType::Water, 0.0);
    fixture
        .mob
        .mob_base()
        .navigation()
        .lock()
        .set_navigation_type(NavigationType::WaterBound);
    let mut swim = RandomStroll::swim::<TestBrainMob>(0.75);

    assert!(swim.try_start(&fixture.ctx()));

    let target = walk_target_block(&fixture).expect("open water is all around");
    assert!(
        !world.get_block_state(target).get_fluid_state().is_empty(),
        "{target:?} must be in water"
    );
}

#[test]
fn random_swim_does_not_run_on_land() {
    let fixture = fixture_on_floor("brain_random_swim_dry");

    assert!(!RandomStroll::swim::<TestBrainMob>(0.75).try_start(&fixture.ctx()));
}

fn status(behavior: &impl BehaviorControl<TestBrainMob>) -> BehaviorStatus {
    behavior.status()
}
