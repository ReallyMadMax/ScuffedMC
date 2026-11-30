//! Tests for `SetEntityLookTarget`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entities;
use steel_utils::ChunkPos;

use super::{BrainFixture, TestBrainMob};
use crate::entity::ai::brain::behavior::{
    BehaviorControl, EntityTracker, PositionTracker, SetEntityLookTarget,
};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
};
use crate::entity::ai::brain::{ActivityData, BrainProvider};
use crate::entity::{Entity, SharedEntity};
use crate::test_support::insert_ready_full_chunk;

const MAX_DIST: f32 = 6.0;

static MEMORIES: [MemoryKey; 2] = [
    memory::LOOK_TARGET.key(),
    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&MEMORIES, &[], Vec::<ActivityData<_>>::new);

fn spawn(fixture: &BrainFixture, entity_type: EntityTypeRef, offset: DVec3) -> SharedEntity {
    let world = fixture.world();
    let mob = Arc::new(TestBrainMob::new(
        entity_type,
        fixture.mob.position() + offset,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<TestBrainMob>::clone(&mob))
        .expect("test mob should attach to the loaded chunk");
    mob
}

fn see(fixture: &BrainFixture, entities: &[&SharedEntity]) {
    let handles = entities
        .iter()
        .map(|entity| LivingEntityHandle::new(Arc::clone(entity)).expect("test mobs are living"))
        .collect();
    fixture.brain().set_memory(
        &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
        NearestVisibleLivingEntities::new(LivingEntityList::new(handles)),
    );
}

fn look_target_position(fixture: &BrainFixture) -> Option<DVec3> {
    fixture
        .brain()
        .get_memory(&memory::LOOK_TARGET)
        .map(|target| target.current_position())
}

#[test]
fn looks_at_the_closest_visible_entity_of_its_type_in_range() {
    let fixture = BrainFixture::new("brain_set_entity_look_target", &PROVIDER);
    insert_ready_full_chunk(fixture.world(), ChunkPos::new(0, 0));
    let cow = spawn(&fixture, &vanilla_entities::COW, DVec3::new(1.0, 0.0, 0.0));
    let far_pig = spawn(&fixture, &vanilla_entities::PIG, DVec3::new(0.0, 0.0, 7.0));
    let pig = spawn(&fixture, &vanilla_entities::PIG, DVec3::new(0.0, 0.0, 3.0));
    let mut look = SetEntityLookTarget::create_for_type(&vanilla_entities::PIG, MAX_DIST);

    see(&fixture, &[&cow, &far_pig]);
    assert!(!look.try_start(&fixture.ctx()), "the only pig is too far");
    assert!(fixture.brain().get_memory(&memory::LOOK_TARGET).is_none());

    see(&fixture, &[&cow, &pig, &far_pig]);
    assert!(look.try_start(&fixture.ctx()));
    let expected =
        PositionTracker::from(EntityTracker::new(Arc::clone(&pig), true)).current_position();
    assert_eq!(look_target_position(&fixture), Some(expected));

    look.do_stop(&fixture.ctx());
    assert!(
        !look.try_start(&fixture.ctx()),
        "only starts while no look target is set"
    );
}
