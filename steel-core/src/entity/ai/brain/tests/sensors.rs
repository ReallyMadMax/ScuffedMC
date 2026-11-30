//! Tests for the hurt-by, in-water, tempting and frog-attackables sensors.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::ChunkPos;
use steel_utils::types::{InteractionHand, UpdateFlags};

use super::{BrainFixture, TestBrainMob};
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities, UuidList,
};
use crate::entity::ai::brain::sensing::{Sensor, SensorType};
use crate::entity::ai::brain::{ActivityData, BrainProvider};
use crate::entity::damage::DamageSource;
use crate::entity::entities::CowEntity;
use crate::entity::{Entity, LivingEntity, RemovalReason, SharedEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{TestPlayerBuilder, insert_ready_full_chunk};
use crate::world::World;

static SENSORS: [SensorType<TestBrainMob>; 4] = [
    SensorType::hurt_by(),
    SensorType::is_in_water(),
    SensorType::frog_temptations(),
    SensorType::frog_attackables(),
];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

fn scan(fixture: &BrainFixture, sensor_type: &SensorType<TestBrainMob>) {
    let mut sensor: Box<dyn Sensor<TestBrainMob>> = sensor_type.create();
    sensor.do_tick(fixture.world(), &fixture.mob);
}

fn spawn_mob(world: &Arc<World>, entity_type: EntityTypeRef, position: DVec3) -> SharedEntity {
    let mob = Arc::new(TestBrainMob::new(
        entity_type,
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<TestBrainMob>::clone(&mob))
        .expect("test mob should attach to the loaded chunk");
    mob
}

fn handle(entity: &SharedEntity) -> LivingEntityHandle {
    LivingEntityHandle::new(Arc::clone(entity)).expect("test mobs are living")
}

#[test]
fn hurt_by_remembers_the_damage_and_its_living_cause() {
    let fixture = BrainFixture::new("brain_sensor_hurt_by", &PROVIDER);
    insert_ready_full_chunk(fixture.world(), ChunkPos::new(0, 0));
    let brain = fixture.brain();
    let attacker = spawn_mob(fixture.world(), &vanilla_entities::ZOMBIE, DVec3::ZERO);

    scan(&fixture, &SENSORS[0]);
    assert!(!brain.has_memory_value(&memory::HURT_BY));

    assert!(fixture.mob.hurt(
        fixture.world(),
        &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(&attacker)),
        0.25,
    ));
    scan(&fixture, &SENSORS[0]);

    assert!(brain.is_memory_value(&memory::HURT_BY, |source| {
        source.damage_type.key == vanilla_damage_types::MOB_ATTACK.key
    }));
    assert!(brain.is_memory_value(&memory::HURT_BY_ENTITY, |cause| cause.is(attacker.as_ref())));

    attacker.set_removed(RemovalReason::Killed);
    scan(&fixture, &SENSORS[0]);
    assert!(
        !brain.has_memory_value(&memory::HURT_BY_ENTITY),
        "a dead cause is forgotten"
    );
}

#[test]
fn is_in_water_tracks_the_body_entering_and_leaving_water() {
    steel_registry::init_vanilla_registry();
    init_behaviors();
    let fixture = BrainFixture::new("brain_sensor_is_in_water", &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let feet = fixture.mob.block_position();
    let brain = fixture.brain();

    fixture.mob.refresh_fluid_contact();
    scan(&fixture, &SENSORS[1]);
    assert!(!brain.has_memory_value(&memory::IS_IN_WATER));

    assert!(world.set_block(
        feet,
        vanilla_blocks::WATER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fixture.mob.refresh_fluid_contact();
    scan(&fixture, &SENSORS[1]);
    assert!(brain.has_memory_value(&memory::IS_IN_WATER));

    assert!(world.set_block(
        feet,
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fixture.mob.refresh_fluid_contact();
    scan(&fixture, &SENSORS[1]);
    assert!(!brain.has_memory_value(&memory::IS_IN_WATER));
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, hand: InteractionHand, item: ItemStack) {
    player.inventory.lock().set_item_in_hand(hand, item);
}

fn tempting_player(fixture: &BrainFixture) -> Option<i32> {
    fixture
        .brain()
        .get_memory(&memory::TEMPTING_PLAYER)
        .map(|player| player.id())
}

#[test]
fn frog_temptations_follow_the_closest_player_holding_frog_food() {
    let fixture = BrainFixture::with_type(
        "brain_sensor_frog_temptations",
        &PROVIDER,
        &vanilla_entities::FROG,
    );
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let near = spawn_player(
        world,
        "Near",
        fixture.mob.position() + DVec3::new(2.0, 0.0, 0.0),
    );
    let far = spawn_player(
        world,
        "Far",
        fixture.mob.position() + DVec3::new(5.0, 0.0, 0.0),
    );
    hold(
        &far,
        InteractionHand::OffHand,
        ItemStack::new(&vanilla_items::SLIME_BALL),
    );
    hold(
        &near,
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::STICK),
    );

    scan(&fixture, &SENSORS[2]);
    assert_eq!(tempting_player(&fixture), Some(far.id()));

    hold(
        &near,
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::SLIME_BALL),
    );
    scan(&fixture, &SENSORS[2]);
    assert_eq!(tempting_player(&fixture), Some(near.id()));

    hold(&near, InteractionHand::MainHand, ItemStack::empty());
    hold(&far, InteractionHand::OffHand, ItemStack::empty());
    scan(&fixture, &SENSORS[2]);
    assert_eq!(tempting_player(&fixture), None);
}

fn see(fixture: &BrainFixture, entities: &[&SharedEntity]) {
    fixture.brain().set_memory(
        &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
        NearestVisibleLivingEntities::new(LivingEntityList::new(
            entities.iter().map(|entity| handle(entity)).collect(),
        )),
    );
}

fn nearest_attackable(fixture: &BrainFixture) -> Option<i32> {
    fixture
        .brain()
        .get_memory(&memory::NEAREST_ATTACKABLE)
        .map(|target| target.id())
}

#[test]
fn frog_attackables_pick_the_closest_reachable_frog_food() {
    let fixture = BrainFixture::new("brain_sensor_frog_attackables", &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let origin = fixture.mob.position();
    let zombie = spawn_mob(world, &vanilla_entities::ZOMBIE, origin + DVec3::X);
    let near_slime = spawn_mob(world, &vanilla_entities::SLIME, origin + 2.0 * DVec3::X);
    let far_slime = spawn_mob(world, &vanilla_entities::SLIME, origin + 4.0 * DVec3::X);
    see(&fixture, &[&zombie, &near_slime, &far_slime]);

    scan(&fixture, &SENSORS[3]);
    assert_eq!(nearest_attackable(&fixture), Some(near_slime.id()));

    fixture.brain().set_memory(
        &memory::UNREACHABLE_TONGUE_TARGETS,
        UuidList::new(vec![near_slime.uuid()]),
    );
    scan(&fixture, &SENSORS[3]);
    assert_eq!(
        nearest_attackable(&fixture),
        Some(far_slime.id()),
        "targets the tongue could not reach are skipped"
    );
}

#[test]
fn frog_attackables_ignore_food_beyond_detection_distance() {
    let fixture = BrainFixture::new("brain_sensor_frog_attackables_range", &PROVIDER);
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    insert_ready_full_chunk(world, ChunkPos::new(1, 0));
    let slime = spawn_mob(
        world,
        &vanilla_entities::SLIME,
        fixture.mob.position() + DVec3::new(10.5, 0.0, 0.0),
    );
    see(&fixture, &[&slime]);
    fixture
        .brain()
        .set_memory(&memory::NEAREST_ATTACKABLE, handle(&slime));

    scan(&fixture, &SENSORS[3]);

    assert_eq!(nearest_attackable(&fixture), None);
}

static ANIMAL_SENSORS: [SensorType<CowEntity>; 1] = [SensorType::food_temptations()];
static ANIMAL_PROVIDER: BrainProvider<CowEntity> =
    BrainProvider::new(&ANIMAL_SENSORS, Vec::<ActivityData<_>>::new);
static FOOD_SENSORS: [SensorType<TestBrainMob>; 1] = [SensorType::food_temptations()];
static FOOD_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&FOOD_SENSORS, Vec::<ActivityData<_>>::new);

#[test]
fn food_temptations_tempt_animals_with_their_food() {
    let fixture = BrainFixture::with_type(
        "brain_sensor_food_temptations",
        &FOOD_PROVIDER,
        &vanilla_entities::FROG,
    );
    let world = fixture.world();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let cow = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        fixture.mob.position(),
        Arc::downgrade(world),
    ));
    ANIMAL_PROVIDER.make_brain(cow.living_base().brain());
    let player = spawn_player(world, "Farmer", cow.position() + 2.0 * DVec3::X);
    let mut sensor = ANIMAL_SENSORS[0].create();
    let cow_tempter = |sensor: &mut Box<dyn Sensor<CowEntity>>| {
        sensor.do_tick(world, &cow);
        cow.living_base()
            .brain()
            .get_memory(&memory::TEMPTING_PLAYER)
            .map(|player| player.id())
    };

    hold(
        &player,
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::SLIME_BALL),
    );
    assert_eq!(
        cow_tempter(&mut sensor),
        None,
        "slime balls are not cow food"
    );

    hold(
        &player,
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::WHEAT),
    );
    assert_eq!(cow_tempter(&mut sensor), Some(player.id()));

    scan(&fixture, &FOOD_SENSORS[0]);
    assert_eq!(
        tempting_player(&fixture),
        None,
        "only animals have food to be tempted by"
    );
}
