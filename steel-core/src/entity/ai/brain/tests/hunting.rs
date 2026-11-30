//! Tests for the same-type adult and axolotl-attackables sensors and the `EraseMemoryIf`,
//! `TryFindLiquid` and conditional `SetWalkTargetFromLookTarget` behaviors.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::{BrainFixture, TestBrainMob};
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::behavior::{
    BehaviorControl, BlockPosTracker, EraseMemoryIf,
    SetWalkTargetFromAttackTargetIfTargetOutOfReach, SetWalkTargetFromLookTarget, TryFindLiquid,
};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
};
use crate::entity::ai::brain::sensing::{Sensor, SensorType};
use crate::entity::ai::brain::{ActivityData, BrainProvider};
use crate::entity::entities::CowEntity;
use crate::entity::{AgeableMob as _, Entity, RemovalReason, SharedEntity, next_entity_id};
use crate::test_support::insert_ready_full_chunk;
use crate::world::World;

/// Vanilla `AxolotlAttackablesSensor.TARGET_DETECTION_DISTANCE`, in blocks.
const TARGET_DETECTION_DISTANCE: f64 = 8.0;
/// Vanilla `AxolotlAi`'s `TryFindLiquid` range and speed.
const FIND_WATER_RANGE: i32 = 6;
const FIND_WATER_SPEED: f32 = 0.15;
const LOOK_WALK_SPEED: f32 = 0.5;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const FLOOR_Y: i32 = 63;
/// Vanilla `AxolotlAi.getSpeedModifierChasing`.
const CHASE_SPEED_IN_WATER: f32 = 0.6;
const CHASE_SPEED_ON_LAND: f32 = 0.15;

static SENSORS: [SensorType<TestBrainMob>; 2] = [
    SensorType::nearest_adult(),
    SensorType::axolotl_attackables(),
];
static MEMORIES: [MemoryKey; 3] = [
    memory::WALK_TARGET.key(),
    memory::LOOK_TARGET.key(),
    memory::ATTACK_TARGET.key(),
];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&MEMORIES, &SENSORS, Vec::<ActivityData<_>>::new);
static CHASE_MEMORIES: [MemoryKey; 4] = [
    memory::WALK_TARGET.key(),
    memory::LOOK_TARGET.key(),
    memory::ATTACK_TARGET.key(),
    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
];
static CHASE_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&CHASE_MEMORIES, &[], Vec::<ActivityData<_>>::new);

fn scan(fixture: &BrainFixture, sensor_type: &SensorType<TestBrainMob>) {
    let mut sensor: Box<dyn Sensor<TestBrainMob>> = sensor_type.create();
    sensor.do_tick(fixture.world(), &fixture.mob);
}

fn spawn(world: &Arc<World>, entity_type: EntityTypeRef, position: DVec3) -> Arc<TestBrainMob> {
    let mob = Arc::new(TestBrainMob::new(
        entity_type,
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<TestBrainMob>::clone(&mob))
        .expect("test mob should attach to the loaded chunk");
    mob.refresh_fluid_contact();
    mob
}

fn handle(entity: SharedEntity) -> LivingEntityHandle {
    LivingEntityHandle::new(entity).expect("test mobs are living")
}

fn see(fixture: &BrainFixture, entities: Vec<SharedEntity>) {
    fixture.brain().set_memory(
        &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
        NearestVisibleLivingEntities::new(LivingEntityList::new(
            entities.into_iter().map(handle).collect(),
        )),
    );
}

fn nearest_attackable(fixture: &BrainFixture) -> Option<i32> {
    fixture
        .brain()
        .get_memory(&memory::NEAREST_ATTACKABLE)
        .map(|target| target.id())
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A water pool over `x < 8` at the fixture mob's height, stone floor everywhere.
fn pool(fixture: &BrainFixture) {
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
            if x < 8 {
                set(
                    world,
                    BlockPos::new(x, FLOOR_Y + 1, z),
                    &vanilla_blocks::WATER,
                );
            }
        }
    }
}

#[test]
fn nearest_adult_remembers_the_closest_grown_mob_of_the_bodys_own_type() {
    let fixture = BrainFixture::with_type(
        "brain_sensor_nearest_adult",
        &PROVIDER,
        &vanilla_entities::COW,
    );
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let origin = fixture.mob.position();
    let pig: SharedEntity = spawn(world, &vanilla_entities::PIG, origin + DVec3::X);
    let cow = |offset: f64, baby: bool| -> SharedEntity {
        let cow = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            origin + offset * DVec3::X,
            Arc::downgrade(world),
        ));
        if baby {
            cow.set_age(cow.get_baby_start_age());
        }
        world
            .try_add_entity(Arc::<CowEntity>::clone(&cow))
            .expect("the cow attaches to the loaded chunk");
        cow
    };
    let calf = cow(2.0, true);
    let adult = cow(4.0, false);
    see(&fixture, vec![pig, calf, Arc::clone(&adult)]);

    scan(&fixture, &SENSORS[0]);

    assert_eq!(
        fixture
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ADULT)
            .map(|found| found.id()),
        Some(adult.id()),
        "other types and babies are skipped"
    );
}

#[test]
fn axolotl_attackables_hunt_prey_in_water_until_a_hunting_cooldown() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::with_type(
        "brain_sensor_axolotl_attackables",
        &PROVIDER,
        &vanilla_entities::AXOLOTL,
    );
    pool(&fixture);
    let world = fixture.world();
    fixture.mob.refresh_fluid_contact();
    let swim = |x: f64, z: f64| DVec3::new(x, f64::from(FLOOR_Y + 1), z);
    let pig = spawn(world, &vanilla_entities::PIG, swim(4.5, 8.5));
    let beached_cod = spawn(
        world,
        &vanilla_entities::COD,
        DVec3::new(10.5, f64::from(FLOOR_Y + 1), 8.5),
    );
    let cod = spawn(world, &vanilla_entities::COD, swim(3.5, 8.5));
    let far_squid = spawn(world, &vanilla_entities::SQUID, swim(1.5, 14.5));
    assert!(far_squid.is_in_water());
    assert!(far_squid.distance_to_sqr(fixture.mob.position()) > TARGET_DETECTION_DISTANCE.powi(2));
    let drowned = spawn(world, &vanilla_entities::DROWNED, swim(1.5, 8.5));
    see(&fixture, vec![Arc::clone(&far_squid) as SharedEntity]);
    scan(&fixture, &SENSORS[1]);
    assert_eq!(
        nearest_attackable(&fixture),
        None,
        "prey beyond eight blocks is out of reach"
    );
    see(
        &fixture,
        vec![
            Arc::clone(&pig) as SharedEntity,
            beached_cod,
            Arc::clone(&cod) as SharedEntity,
            far_squid as SharedEntity,
            Arc::clone(&drowned) as SharedEntity,
        ],
    );

    scan(&fixture, &SENSORS[1]);
    assert_eq!(
        nearest_attackable(&fixture),
        Some(cod.id()),
        "the closest hunt target in water within reach"
    );

    fixture
        .brain()
        .set_memory_with_expiry(&memory::HAS_HUNTING_COOLDOWN, true, 2400);
    scan(&fixture, &SENSORS[1]);
    assert_eq!(
        nearest_attackable(&fixture),
        Some(drowned.id()),
        "a hunting cooldown spares prey but not hostiles"
    );
}

#[test]
fn erase_memory_if_erases_the_memory_only_when_its_predicate_holds() {
    let fixture = BrainFixture::new("brain_erase_memory_if", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(
        &memory::NEAREST_ATTACKABLE,
        handle(Arc::clone(&fixture.entity)),
    );
    let mut keep = EraseMemoryIf::create(|_: &TestBrainMob| false, &memory::NEAREST_ATTACKABLE);
    let mut erase = EraseMemoryIf::create(|_: &TestBrainMob| true, &memory::NEAREST_ATTACKABLE);

    assert!(!keep.try_start(&fixture.ctx()));
    assert!(brain.has_memory_value(&memory::NEAREST_ATTACKABLE));

    assert!(erase.try_start(&fixture.ctx()));
    assert!(!brain.has_memory_value(&memory::NEAREST_ATTACKABLE));
}

#[test]
fn try_find_liquid_heads_for_nearby_water_open_to_the_air() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::new("brain_try_find_liquid", &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
        }
    }
    let body = fixture.mob.block_position();
    let covered = BlockPos::new(body.x() + 2, FLOOR_Y, body.z());
    let open = BlockPos::new(body.x() - 4, FLOOR_Y, body.z());
    // Waterlogged plants hold water but are no liquid block.
    let seagrass = BlockPos::new(body.x(), FLOOR_Y, body.z() + 2);
    set(world, covered, &vanilla_blocks::WATER);
    set(world, covered.above(), &vanilla_blocks::STONE);
    set(world, open, &vanilla_blocks::WATER);
    set(world, seagrass, &vanilla_blocks::SEAGRASS);
    let brain = fixture.brain();
    let mut find = TryFindLiquid::create(
        FIND_WATER_RANGE,
        FIND_WATER_SPEED,
        FluidTag::AXOLOTL_TRIES_TO_FIND,
    );

    assert!(find.try_start(&fixture.ctx()));

    let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET) else {
        panic!("the body heads for water");
    };
    assert_eq!(walk_target.target().current_block_position(), open);
    assert!((walk_target.speed_modifier() - FIND_WATER_SPEED).abs() < f32::EPSILON);
    assert_eq!(
        brain
            .get_memory(&memory::LOOK_TARGET)
            .map(|target| target.current_block_position()),
        Some(open)
    );

    brain.erase_memory(&memory::WALK_TARGET);
    set(world, body, &vanilla_blocks::WATER);
    fixture.advance_time();
    let mut again = TryFindLiquid::create(
        FIND_WATER_RANGE,
        FIND_WATER_SPEED,
        FluidTag::AXOLOTL_TRIES_TO_FIND,
    );
    assert!(
        !again.try_start(&fixture.ctx()),
        "a body already in water stays"
    );
}

#[test]
fn set_walk_target_from_look_target_needs_its_predicate_and_uses_its_speed() {
    let fixture = BrainFixture::new("brain_walk_to_look_target_if", &PROVIDER);
    let brain = fixture.brain();
    let target = BlockPos::new(12, FLOOR_Y + 1, 8);
    brain.set_memory(&memory::LOOK_TARGET, BlockPosTracker::new(target).into());
    let mut refuse = SetWalkTargetFromLookTarget::create_if(
        |_: &TestBrainMob| false,
        |_: &TestBrainMob| LOOK_WALK_SPEED,
        LOOK_WALK_CLOSE_ENOUGH,
    );
    let mut accept = SetWalkTargetFromLookTarget::create_if(
        |_: &TestBrainMob| true,
        |_: &TestBrainMob| LOOK_WALK_SPEED,
        LOOK_WALK_CLOSE_ENOUGH,
    );

    assert!(!refuse.try_start(&fixture.ctx()));
    assert!(!brain.has_memory_value(&memory::WALK_TARGET));

    assert!(accept.try_start(&fixture.ctx()));
    let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET) else {
        panic!("the walk target is set");
    };
    assert_eq!(walk_target.target().current_block_position(), target);
    assert!((walk_target.speed_modifier() - LOOK_WALK_SPEED).abs() < f32::EPSILON);
    assert_eq!(walk_target.close_enough_dist(), LOOK_WALK_CLOSE_ENOUGH);
}

#[test]
fn chasing_an_attack_target_out_of_reach_walks_at_the_bodys_own_speed() {
    let fixture = BrainFixture::new("brain_chase_speed_fn", &CHASE_PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let prey = spawn(
        world,
        &vanilla_entities::COD,
        fixture.mob.position() + DVec3::new(5.0, 0.0, 0.0),
    );
    let brain = fixture.brain();
    brain.set_memory(
        &memory::ATTACK_TARGET,
        handle(Arc::clone(&prey) as SharedEntity),
    );
    let mut chase =
        SetWalkTargetFromAttackTargetIfTargetOutOfReach::create_with(|body: &TestBrainMob| {
            if body.is_in_water() {
                CHASE_SPEED_IN_WATER
            } else {
                CHASE_SPEED_ON_LAND
            }
        });

    assert!(chase.try_start(&fixture.ctx()));

    let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET) else {
        panic!("the body chases its target");
    };
    assert!((walk_target.speed_modifier() - CHASE_SPEED_ON_LAND).abs() < f32::EPSILON);
}

#[test]
fn axolotls_hunt_every_fish_squid_and_tadpole_but_not_other_water_mobs() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::with_type(
        "brain_sensor_axolotl_hunt_targets",
        &PROVIDER,
        &vanilla_entities::AXOLOTL,
    );
    pool(&fixture);
    let world = fixture.world();
    let in_water = DVec3::new(4.5, f64::from(FLOOR_Y + 1), 8.5);
    for (entity_type, hunted) in [
        (&vanilla_entities::COD, true),
        (&vanilla_entities::SALMON, true),
        (&vanilla_entities::PUFFERFISH, true),
        (&vanilla_entities::TROPICAL_FISH, true),
        (&vanilla_entities::SQUID, true),
        (&vanilla_entities::GLOW_SQUID, true),
        (&vanilla_entities::TADPOLE, true),
        (&vanilla_entities::DOLPHIN, false),
        (&vanilla_entities::TURTLE, false),
        (&vanilla_entities::AXOLOTL, false),
    ] {
        let mob = spawn(world, entity_type, in_water);
        see(&fixture, vec![Arc::clone(&mob) as SharedEntity]);
        scan(&fixture, &SENSORS[1]);
        assert_eq!(
            nearest_attackable(&fixture).is_some(),
            hunted,
            "{}",
            entity_type.key
        );
        mob.set_removed(RemovalReason::Discarded);
    }
}
