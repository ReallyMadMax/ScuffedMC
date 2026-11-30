use std::sync::Arc;

use super::Sensor;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::world::World;

/// Remembers whether the body is in water (vanilla `IsInWaterSensor`).
pub struct IsInWaterSensor;

impl IsInWaterSensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for IsInWaterSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::IS_IN_WATER.key()]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &E) {
        let brain = body.living_base().brain();
        if body.is_in_water() {
            brain.set_memory(&memory::IS_IN_WATER, ());
        } else {
            brain.erase_memory(&memory::IS_IN_WATER);
        }
    }
}
