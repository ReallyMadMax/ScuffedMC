//! Vanilla `BreezeAttackEntitySensor`.

use std::sync::Arc;

use steel_utils::Identifier;

use super::BreezeEntity;
use crate::entity::LivingEntity as _;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::brain::sensing::{
    NearestLivingEntitySensor, Sensor, SensorType, is_entity_attackable,
};
use crate::entity::entity_selector::no_creative_or_spectator;
use crate::world::World;

/// Vanilla `SensorType.BREEZE_ATTACK_ENTITY_SENSOR`.
pub(super) const fn breeze_attack_entity_sensor() -> SensorType<BreezeEntity> {
    SensorType::new(
        Identifier::vanilla_static("breeze_attack_entity_sensor"),
        BreezeAttackEntitySensor::create,
    )
}

/// Remembers the living entities nearby, then the closest attackable one as
/// `NEAREST_ATTACKABLE`.
struct BreezeAttackEntitySensor;

impl BreezeAttackEntitySensor {
    fn create() -> Box<dyn Sensor<BreezeEntity>> {
        Box::new(Self)
    }
}

impl Sensor<BreezeEntity> for BreezeAttackEntitySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        let mut requires = Sensor::<BreezeEntity>::requires(&NearestLivingEntitySensor);
        requires.push(memory::NEAREST_ATTACKABLE.key());
        requires
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &BreezeEntity) {
        Sensor::<BreezeEntity>::do_tick(&mut NearestLivingEntitySensor, world, body);
        let brain = body.living_base().brain();
        let attackable = brain
            .get_memory(&memory::NEAREST_LIVING_ENTITIES)
            .and_then(|entities| {
                entities
                    .iter()
                    .find(|entity| {
                        no_creative_or_spectator(entity.entity().as_ref())
                            && entity
                                .living()
                                .is_some_and(|living| is_entity_attackable(world, body, living))
                    })
                    .cloned()
            });
        brain.set_memory_or_erase(&memory::NEAREST_ATTACKABLE, attackable);
    }
}
