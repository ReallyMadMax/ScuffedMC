use std::sync::Arc;

use super::{Sensor, follow_range};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
};
use crate::entity::{Entity, LivingEntity};
use crate::world::World;

/// Remembers the living entities within follow range, closest first
/// (vanilla `NearestLivingEntitySensor`).
pub struct NearestLivingEntitySensor;

impl NearestLivingEntitySensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for NearestLivingEntitySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_LIVING_ENTITIES.key(),
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
        ]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        let range = follow_range(body);
        let search_area = body.bounding_box().inflate(range);
        let body_id = body.id();
        let mut living_entities: Vec<LivingEntityHandle> = world
            .get_entities_of_class_matching(&search_area, |entity| {
                entity.id() != body_id
                    && entity.as_living_entity().is_some()
                    && Entity::is_alive(entity)
            })
            .into_iter()
            .filter_map(LivingEntityHandle::new)
            .collect();
        let position = body.position();
        living_entities.sort_by(|left, right| {
            left.distance_to_sqr(position)
                .total_cmp(&right.distance_to_sqr(position))
        });

        let living_entities = LivingEntityList::new(living_entities);
        let brain = body.living_base().brain();
        brain.set_memory(&memory::NEAREST_LIVING_ENTITIES, living_entities.clone());
        brain.set_memory(
            &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
            NearestVisibleLivingEntities::new(living_entities),
        );
    }
}
