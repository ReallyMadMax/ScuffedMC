//! Tests for the `NEAREST_ADULT_ANY_TYPE` sensor and `BabyFollowAdult`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entities;
use steel_utils::ChunkPos;
use steel_utils::value_providers::UniformIntProvider;

use super::{BrainFixture, TestBrainMob};
use crate::entity::ai::brain::behavior::{
    BabyFollowAdult, BehaviorContext, BehaviorControl, PositionTracker,
};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities,
};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
use crate::entity::entities::CowEntity;
use crate::entity::{Entity, LivingEntity, Mob, SharedEntity, next_entity_id};
use crate::test_support::insert_ready_full_chunk;
use crate::world::World;

/// Vanilla `HappyGhastAi.ADULT_FOLLOW_RANGE`.
const FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 3,
    max_inclusive: 16,
};
const SPEED_MODIFIER: f32 = 1.1;

static SENSORS: [SensorType<TestBrainMob>; 1] = [SensorType::nearest_adult_any_type()];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

fn follow_activities() -> Vec<ActivityData<CowEntity>> {
    vec![ActivityData::create(
        Activity::IDLE,
        0,
        vec![Box::new(BabyFollowAdult::create(
            FOLLOW_RANGE,
            SPEED_MODIFIER,
        ))],
    )]
}

static COW_PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], follow_activities);

fn spawn_cow(world: &Arc<World>, position: DVec3, baby: bool) -> Arc<CowEntity> {
    let cow = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    cow.set_baby(baby);
    world
        .try_add_entity(Arc::<CowEntity>::clone(&cow))
        .expect("the cow should attach to the loaded chunk");
    cow
}

fn spawn_other(world: &Arc<World>, entity_type: EntityTypeRef, position: DVec3) -> SharedEntity {
    let mob = Arc::new(TestBrainMob::new(
        entity_type,
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<TestBrainMob>::clone(&mob))
        .expect("the mob should attach to the loaded chunk");
    mob
}

fn handle(entity: SharedEntity) -> LivingEntityHandle {
    LivingEntityHandle::new(entity).expect("test mobs are living")
}

#[test]
fn nearest_adult_any_type_skips_babies_and_unfollowable_types() {
    let fixture = BrainFixture::new("brain_sensor_nearest_adult_any_type", &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let position = fixture.mob.position();
    let baby = spawn_cow(world, position + DVec3::new(1.0, 0.0, 0.0), true);
    let zombie = spawn_other(
        world,
        &vanilla_entities::ZOMBIE,
        position + DVec3::new(2.0, 0.0, 0.0),
    );
    let adult = spawn_cow(world, position + DVec3::new(3.0, 0.0, 0.0), false);
    let brain = fixture.brain();
    brain.set_memory(
        &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
        NearestVisibleLivingEntities::new(LivingEntityList::new(vec![
            handle(baby),
            handle(zombie),
            handle(Arc::<CowEntity>::clone(&adult)),
        ])),
    );

    SENSORS[0].create().do_tick(world, &fixture.mob);

    assert!(
        brain.is_memory_value(&memory::NEAREST_VISIBLE_ADULT, |remembered| remembered
            .is(adult.as_ref())),
        "the adult cow is the closest followable adult"
    );

    brain.set_memory(
        &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
        NearestVisibleLivingEntities::empty(),
    );
    SENSORS[0].create().do_tick(world, &fixture.mob);
    assert!(!brain.has_memory_value(&memory::NEAREST_VISIBLE_ADULT));
}

/// Whether a baby or adult cow starts following an adult `distance` blocks away,
/// and the walk target it chose.
fn follow_from(key: &'static str, baby: bool, distance: f64) -> Option<(f32, i32, bool)> {
    let fixture = BrainFixture::new(key, &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    insert_ready_full_chunk(world, ChunkPos::new(1, 0));
    let start = DVec3::new(1.5, 64.0, 1.5);
    let body = spawn_cow(world, start, baby);
    COW_PROVIDER.make_brain(body.living_base().brain());
    let adult = spawn_cow(world, start + DVec3::new(distance, 0.0, 0.0), false);
    let brain = body.living_base().brain();
    brain.set_memory(
        &memory::NEAREST_VISIBLE_ADULT,
        handle(Arc::<CowEntity>::clone(&adult)),
    );

    let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
    let ctx = BehaviorContext {
        world,
        body: body.as_ref(),
        entity: &entity,
        game_time: world.game_time(),
    };
    let mut behavior = BabyFollowAdult::create(FOLLOW_RANGE, SPEED_MODIFIER);
    if !BehaviorControl::<CowEntity>::try_start(&mut behavior, &ctx) {
        return None;
    }

    let walk_target = brain
        .get_memory(&memory::WALK_TARGET)
        .expect("following sets a walk target");
    let looks_at_adult = brain
        .get_memory(&memory::LOOK_TARGET)
        .is_some_and(|look| matches!(look, PositionTracker::Entity(tracker) if tracker.entity().id() == adult.id()));
    Some((
        walk_target.speed_modifier(),
        walk_target.close_enough_dist(),
        looks_at_adult,
    ))
}

#[test]
fn babies_follow_adults_within_the_follow_range() {
    assert_eq!(
        follow_from("brain_baby_follow_adult_in_range", true, 10.0),
        Some((SPEED_MODIFIER, FOLLOW_RANGE.min_inclusive - 1, true))
    );
}

#[test]
fn babies_ignore_adults_too_close_or_too_far() {
    assert_eq!(
        follow_from("brain_baby_follow_adult_too_close", true, 2.5),
        None
    );
    assert_eq!(
        follow_from("brain_baby_follow_adult_too_far", true, 17.5),
        None
    );
    assert!(
        follow_from("brain_baby_follow_adult_edge", true, 16.5).is_some(),
        "the range reaches one block past its maximum"
    );
}

#[test]
fn adults_do_not_follow_adults() {
    assert_eq!(
        follow_from("brain_baby_follow_adult_adult_body", false, 10.0),
        None
    );
}
