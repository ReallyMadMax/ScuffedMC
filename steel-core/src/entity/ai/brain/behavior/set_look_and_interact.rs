//! Vanilla `SetLookAndInteract`.

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present, registered,
};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory;

/// Picks the closest visible mob of a type to interact with and looks at it (vanilla
/// `SetLookAndInteract`).
pub struct SetLookAndInteract;

impl SetLookAndInteract {
    /// Remembers the closest visible mob of `entity_type` within `interaction_range`
    /// blocks as the interaction target and looks at its eyes.
    pub fn create<E: LivingEntity>(
        entity_type: EntityTypeRef,
        interaction_range: i32,
    ) -> impl BehaviorControl<E> {
        let interaction_range_sqr = f64::from(interaction_range * interaction_range);
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                absent(&memory::INTERACTION_TARGET),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (look_target, interaction_target, nearest_entities)| {
                let position = ctx.body.position();
                let Some(closest) = nearest_entities.get().find_closest(ctx.body, |entity| {
                    entity.distance_to_sqr(position) <= interaction_range_sqr
                        && entity.entity_type() == entity_type
                }) else {
                    return false;
                };

                let brain = ctx.brain();
                let entity = Arc::clone(closest.entity());
                interaction_target.set(brain, closest);
                look_target.set(brain, EntityTracker::new(entity, true).into());
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::entity_type::EntityTypeRef;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::SetLookAndInteract;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl, PositionTracker};
    use crate::entity::ai::brain::memory::{
        self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities,
    };
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const BODY_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);
    const INTERACTION_RANGE: i32 = 4;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![ActivityData::create(
            Activity::IDLE,
            0,
            vec![Box::new(SetLookAndInteract::create(
                &vanilla_entities::COW,
                INTERACTION_RANGE,
            ))],
        )]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    /// A cow body stands in for a mob of `entity_type`: only the type is checked.
    fn spawn(world: &Arc<World>, entity_type: EntityTypeRef, distance: f64) -> SharedEntity {
        let mob = Arc::new(CowEntity::new(
            entity_type,
            next_entity_id(),
            BODY_POSITION + DVec3::new(distance, 0.0, 0.0),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<CowEntity>::clone(&mob))
            .expect("the mob attaches to the loaded chunk");
        mob
    }

    #[test]
    fn the_body_looks_at_the_closest_mob_of_the_type_within_range() {
        init_vanilla_registry();
        let fixture = fresh_test_world("set_look_and_interact");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let body = Arc::new(CowEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            BODY_POSITION,
            Arc::downgrade(world),
        ));
        PROVIDER.make_brain(body.living_base().brain());
        let brain = body.living_base().brain();
        let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
        let ctx = BehaviorContext {
            world,
            body: body.as_ref(),
            entity: &entity,
            game_time: world.game_time(),
        };
        let villager = spawn(world, &vanilla_entities::VILLAGER, 1.0);
        let far_cow = spawn(world, &vanilla_entities::COW, 4.5);
        let see = |entities: &[&SharedEntity]| {
            brain.set_memory(
                &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
                NearestVisibleLivingEntities::new(LivingEntityList::new(
                    entities
                        .iter()
                        .map(|entity| {
                            LivingEntityHandle::new(Arc::clone(entity)).expect("cows are living")
                        })
                        .collect(),
                )),
            );
        };
        let mut behavior = SetLookAndInteract::create(&vanilla_entities::COW, INTERACTION_RANGE);

        see(&[&villager, &far_cow]);
        assert!(!behavior.try_start(&ctx), "the only cow is out of range");

        let cow = spawn(world, &vanilla_entities::COW, 4.0);
        see(&[&villager, &cow, &far_cow]);
        assert!(behavior.try_start(&ctx));
        assert!(
            brain.is_memory_value(&memory::INTERACTION_TARGET, |target| target
                .is(cow.as_ref()))
        );
        let looks_at_cow_eyes = brain.get_memory(&memory::LOOK_TARGET).is_some_and(|look| {
            matches!(&look, PositionTracker::Entity(tracker) if tracker.entity().id() == cow.id())
                && look.current_position().y > cow.position().y
        });
        assert!(looks_at_cow_eyes);

        assert!(
            !behavior.try_start(&ctx),
            "a body already interacting picks no one new"
        );
    }
}
