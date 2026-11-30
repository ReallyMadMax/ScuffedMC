use std::sync::Arc;

use super::Sensor;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey};
use crate::entity::{Entity, LivingEntity};
use crate::world::World;

/// Remembers the last damage the body took and the living entity behind it
/// (vanilla `HurtBySensor`).
pub struct HurtBySensor;

impl HurtBySensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for HurtBySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::HURT_BY.key(), memory::HURT_BY_ENTITY.key()]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        let brain = body.living_base().brain();
        match body.last_damage_source() {
            Some(damage_source) => {
                let causing_entity = damage_source
                    .causing_entity()
                    .and_then(|entity| LivingEntityHandle::new(Arc::clone(entity)));
                brain.set_memory(&memory::HURT_BY, damage_source);
                if let Some(causing_entity) = causing_entity {
                    brain.set_memory(&memory::HURT_BY_ENTITY, causing_entity);
                }
            }
            None => brain.erase_memory(&memory::HURT_BY),
        }

        let hurt_by_entity_gone =
            brain
                .get_memory(&memory::HURT_BY_ENTITY)
                .is_some_and(|hurt_by| {
                    !Entity::is_alive(hurt_by.entity().as_ref())
                        || hurt_by
                            .level()
                            .is_none_or(|level| !Arc::ptr_eq(&level, world))
                });
        if hurt_by_entity_gone {
            brain.erase_memory(&memory::HURT_BY_ENTITY);
        }
    }
}
