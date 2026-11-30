use std::sync::Arc;

use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};

use super::{NearestVisibleLivingEntitySensor, Sensor, is_entity_attackable};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, MemoryModuleType};
use crate::world::World;

/// Vanilla `AxolotlAttackablesSensor.TARGET_DETECTION_DISTANCE`, in blocks.
const TARGET_DETECTION_DISTANCE: f64 = 8.0;

/// Remembers the closest visible prey or hostile an axolotl can attack in water
/// (vanilla `AxolotlAttackablesSensor`).
pub struct AxolotlAttackablesSensor;

impl AxolotlAttackablesSensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }

    /// Prey the body hunts unless it is still full from its last hunt.
    fn is_hunt_target(body: &dyn LivingEntity, entity: &LivingEntityHandle) -> bool {
        !body
            .living_base()
            .brain()
            .has_memory_value(&memory::HAS_HUNTING_COOLDOWN)
            && REGISTRY
                .entity_types
                .is_in_tag(entity.entity_type(), &EntityTypeTag::AXOLOTL_HUNT_TARGETS)
    }

    fn is_hostile_target(entity: &LivingEntityHandle) -> bool {
        REGISTRY.entity_types.is_in_tag(
            entity.entity_type(),
            &EntityTypeTag::AXOLOTL_ALWAYS_HOSTILES,
        )
    }
}

impl<E: LivingEntity> NearestVisibleLivingEntitySensor<E> for AxolotlAttackablesSensor {
    fn is_matching_entity(&self, world: &World, body: &E, entity: &LivingEntityHandle) -> bool {
        let Some(living) = entity.living() else {
            return false;
        };
        living.distance_to_sqr(body.position())
            <= TARGET_DETECTION_DISTANCE * TARGET_DETECTION_DISTANCE
            && living.is_in_water()
            && (Self::is_hostile_target(entity) || Self::is_hunt_target(body, entity))
            && is_entity_attackable(world, body, living)
    }

    fn memory_to_set(&self) -> &'static MemoryModuleType<LivingEntityHandle> {
        &memory::NEAREST_ATTACKABLE
    }
}

impl<E: LivingEntity> Sensor<E> for AxolotlAttackablesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        let mut requires = NearestVisibleLivingEntitySensor::<E>::requires_nearest_visible(self);
        requires.push(memory::HAS_HUNTING_COOLDOWN.key());
        requires
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        self.tick_nearest_visible(world, body);
    }
}
