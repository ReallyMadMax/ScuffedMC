use std::sync::Arc;

use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};

use super::Sensor;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::world::World;

/// Remembers the closest visible adult of any followable friendly type (vanilla
/// `AdultSensorAnyType`, the `NEAREST_ADULT_ANY_TYPE` sensor).
pub struct AdultSensorAnyType;

impl AdultSensorAnyType {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for AdultSensorAnyType {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_VISIBLE_ADULT.key(),
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
        ]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &E) {
        let brain = body.living_base().brain();
        let Some(visible) = brain.get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES) else {
            return;
        };
        let adult = visible.find_closest(body, |entity| {
            REGISTRY.entity_types.is_in_tag(
                entity.entity_type(),
                &EntityTypeTag::FOLLOWABLE_FRIENDLY_MOBS,
            ) && entity.living().is_some_and(|living| !living.is_baby())
        });
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_ADULT, adult);
    }
}

/// Remembers the closest visible adult of the body's own type (vanilla `AdultSensor`, the
/// `NEAREST_ADULT` sensor).
pub struct AdultSensor;

impl AdultSensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for AdultSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_VISIBLE_ADULT.key(),
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
        ]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &E) {
        let brain = body.living_base().brain();
        let Some(visible) = brain.get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES) else {
            return;
        };
        let adult = visible.find_closest(body, |entity| {
            entity.entity_type() == body.entity_type()
                && entity.living().is_some_and(|living| !living.is_baby())
        });
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_ADULT, adult);
    }
}
