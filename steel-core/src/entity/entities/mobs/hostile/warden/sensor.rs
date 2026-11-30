//! Vanilla `WardenEntitySensor`.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::Identifier;

use super::WardenEntity;
use crate::entity::LivingEntity as _;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey};
use crate::entity::ai::brain::sensing::{NearestLivingEntitySensor, Sensor, SensorType};
use crate::world::World;

/// Vanilla `SensorType.WARDEN_ENTITY_SENSOR`.
pub(super) const fn warden_entity_sensor() -> SensorType<WardenEntity> {
    SensorType::new(
        Identifier::vanilla_static("warden_entity_sensor"),
        WardenEntitySensor::create,
    )
}

/// Remembers the living entities nearby, then the closest one the warden can target as
/// `NEAREST_ATTACKABLE`, players before anything else.
struct WardenEntitySensor;

impl WardenEntitySensor {
    fn create() -> Box<dyn Sensor<WardenEntity>> {
        Box::new(Self)
    }

    /// Vanilla `getClosest`: the closest targetable entity `test` accepts.
    fn closest(
        body: &WardenEntity,
        test: impl Fn(&LivingEntityHandle) -> bool,
    ) -> Option<LivingEntityHandle> {
        let entities = body
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_LIVING_ENTITIES)?;
        entities
            .iter()
            .find(|entity| body.can_target_entity(entity.entity().as_ref()) && test(entity))
            .cloned()
    }
}

impl Sensor<WardenEntity> for WardenEntitySensor {
    fn requires(&self) -> Vec<MemoryKey> {
        let mut requires = Sensor::<WardenEntity>::requires(&NearestLivingEntitySensor);
        requires.push(memory::NEAREST_ATTACKABLE.key());
        requires
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &WardenEntity) {
        Sensor::<WardenEntity>::do_tick(&mut NearestLivingEntitySensor, world, body);
        let is_player =
            |entity: &LivingEntityHandle| entity.entity_type() == &vanilla_entities::PLAYER;
        let closest = Self::closest(body, is_player)
            .or_else(|| Self::closest(body, |entity| !is_player(entity)));
        body.living_base()
            .brain()
            .set_memory_or_erase(&memory::NEAREST_ATTACKABLE, closest);
    }
}
