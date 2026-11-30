use std::sync::Arc;

use super::{NearestVisibleLivingEntitySensor, Sensor, is_entity_attackable};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, MemoryModuleType};
use crate::entity::entities::FrogEntity;
use crate::world::World;

/// Vanilla `FrogAttackablesSensor.TARGET_DETECTION_DISTANCE`, in blocks.
const TARGET_DETECTION_DISTANCE: f64 = 10.0;

/// Remembers the closest visible entity a frog can eat and has not given up on
/// reaching (vanilla `FrogAttackablesSensor`).
pub struct FrogAttackablesSensor;

impl FrogAttackablesSensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }

    fn is_unreachable_attack_target(body: &dyn LivingEntity, entity: &LivingEntityHandle) -> bool {
        body.living_base()
            .brain()
            .is_memory_value(&memory::UNREACHABLE_TONGUE_TARGETS, |targets| {
                targets.contains(&entity.uuid())
            })
    }
}

impl<E: LivingEntity> NearestVisibleLivingEntitySensor<E> for FrogAttackablesSensor {
    fn is_matching_entity(&self, world: &World, body: &E, entity: &LivingEntityHandle) -> bool {
        let Some(living) = entity.living() else {
            return false;
        };
        is_entity_attackable(world, body, living)
            && FrogEntity::can_eat(living)
            && !Self::is_unreachable_attack_target(body, entity)
            && living.distance_to_sqr(body.position())
                < TARGET_DETECTION_DISTANCE * TARGET_DETECTION_DISTANCE
    }

    fn memory_to_set(&self) -> &'static MemoryModuleType<LivingEntityHandle> {
        &memory::NEAREST_ATTACKABLE
    }
}

impl<E: LivingEntity> Sensor<E> for FrogAttackablesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        let mut requires = NearestVisibleLivingEntitySensor::<E>::requires_nearest_visible(self);
        requires.push(memory::UNREACHABLE_TONGUE_TARGETS.key());
        requires
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        self.tick_nearest_visible(world, body);
    }
}
