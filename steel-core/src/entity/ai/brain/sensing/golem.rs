//! Vanilla `GolemSensor`.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::Identifier;

use super::{Sensor, SensorType};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::world::World;

/// Vanilla `GolemSensor.GOLEM_SCAN_RATE`, in ticks.
const GOLEM_SCAN_RATE: i32 = 200;
/// Vanilla `GolemSensor.MEMORY_TIME_TO_LIVE`, in brain ticks.
const MEMORY_TIME_TO_LIVE: i64 = 599;

/// Remembers for a while that an iron golem is among the nearby living entities
/// (vanilla `GolemSensor`, the `GOLEM_DETECTED` sensor).
pub struct GolemSensor {
    scan_rate: i32,
}

impl GolemSensor {
    /// A sensor scanning every [`GOLEM_SCAN_RATE`] ticks.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_scan_rate(GOLEM_SCAN_RATE)
    }

    /// A sensor scanning every `scan_rate` ticks.
    #[must_use]
    pub const fn with_scan_rate(scan_rate: i32) -> Self {
        Self { scan_rate }
    }

    fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self::new())
    }

    /// Marks a golem as detected when one is among `body`'s `NEAREST_LIVING_ENTITIES`.
    pub fn check_for_nearby_golem(body: &dyn LivingEntity) {
        let Some(living_entities) = body
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_LIVING_ENTITIES)
        else {
            return;
        };
        let golem_present = living_entities
            .iter()
            .any(|entity| entity.entity_type() == &vanilla_entities::IRON_GOLEM);
        if golem_present {
            Self::golem_detected(body);
        }
    }

    /// Makes `body` remember a golem for [`MEMORY_TIME_TO_LIVE`] brain ticks.
    pub fn golem_detected(body: &dyn LivingEntity) {
        body.living_base().brain().set_memory_with_expiry(
            &memory::GOLEM_DETECTED_RECENTLY,
            true,
            MEMORY_TIME_TO_LIVE,
        );
    }
}

impl Default for GolemSensor {
    fn default() -> Self {
        Self::new()
    }
}

impl<E: LivingEntity> Sensor<E> for GolemSensor {
    fn scan_rate(&self) -> i32 {
        self.scan_rate
    }

    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_LIVING_ENTITIES.key(),
            memory::GOLEM_DETECTED_RECENTLY.key(),
        ]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &E) {
        Self::check_for_nearby_golem(body);
    }
}

impl<E: LivingEntity> SensorType<E> {
    /// Vanilla `SensorType.GOLEM_DETECTED`.
    #[must_use]
    pub const fn golem_detected() -> Self {
        Self::new(
            Identifier::vanilla_static("golem_detected"),
            GolemSensor::create::<E>,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};

    use super::GolemSensor;
    use crate::entity::ai::brain::memory::{self, LivingEntityHandle, LivingEntityList};
    use crate::entity::ai::brain::sensing::SensorType;
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::{CowEntity, IronGolemEntity};
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::test_world;

    static SENSORS: [SensorType<CowEntity>; 1] = [SensorType::golem_detected()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

    fn detached_cow() -> CowEntity {
        let cow = CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            DVec3::ZERO,
            Weak::new(),
        );
        PROVIDER.make_brain(cow.living_base().brain());
        cow
    }

    fn nearby(entities: Vec<SharedEntity>) -> LivingEntityList {
        LivingEntityList::new(
            entities
                .into_iter()
                .map(|entity| LivingEntityHandle::new(entity).expect("test mobs are living"))
                .collect(),
        )
    }

    #[test]
    fn a_nearby_iron_golem_is_remembered_for_a_while() {
        init_vanilla_registry();
        let body = detached_cow();
        let brain = body.living_base().brain();
        let golem: SharedEntity = Arc::new(IronGolemEntity::new(
            &vanilla_entities::IRON_GOLEM,
            next_entity_id(),
            DVec3::ZERO,
            Weak::new(),
        ));
        brain.set_memory(&memory::NEAREST_LIVING_ENTITIES, nearby(vec![golem]));

        let mut sensor = SensorType::<CowEntity>::golem_detected().create();
        sensor.do_tick(test_world(), &body);

        assert_eq!(
            brain.get_memory(&memory::GOLEM_DETECTED_RECENTLY),
            Some(true)
        );
        assert_eq!(
            brain.time_until_expiry(&memory::GOLEM_DETECTED_RECENTLY),
            Some(599),
            "the memory lasts just under 30 seconds"
        );
    }

    #[test]
    fn other_mobs_or_no_nearby_mobs_leave_the_memory_alone() {
        init_vanilla_registry();
        let body = detached_cow();
        let brain = body.living_base().brain();
        let world = test_world();
        let mut sensor = SensorType::<CowEntity>::golem_detected().create();

        sensor.do_tick(world, &body);
        assert!(!brain.has_memory_value(&memory::GOLEM_DETECTED_RECENTLY));

        let cow: SharedEntity = Arc::new(detached_cow());
        brain.set_memory(&memory::NEAREST_LIVING_ENTITIES, nearby(vec![cow]));
        sensor.do_tick(world, &body);
        assert!(!brain.has_memory_value(&memory::GOLEM_DETECTED_RECENTLY));

        brain.set_memory(&memory::GOLEM_DETECTED_RECENTLY, true);
        sensor.do_tick(world, &body);
        assert_eq!(
            brain.time_until_expiry(&memory::GOLEM_DETECTED_RECENTLY),
            Some(i64::MAX),
            "without a golem the sensor neither refreshes nor erases the memory"
        );
    }

    #[test]
    fn golem_detected_sets_the_memory_directly() {
        init_vanilla_registry();
        let body = detached_cow();

        GolemSensor::golem_detected(&body);

        assert_eq!(
            body.living_base()
                .brain()
                .get_memory(&memory::GOLEM_DETECTED_RECENTLY),
            Some(true)
        );
    }
}
