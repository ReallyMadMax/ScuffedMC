use std::sync::Arc;

use super::Sensor;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryKey, MemoryModuleType};
use crate::world::World;

/// Remembers for a while that a living entity matching a test is nearby, and forgets
/// it while the body is not ready (vanilla `MobSensor`).
pub struct MobSensor<T: ?Sized> {
    scan_rate: i32,
    mob_test: fn(&T, &dyn LivingEntity) -> bool,
    ready_test: fn(&T) -> bool,
    to_set: &'static MemoryModuleType<bool>,
    memory_time_to_live: i64,
}

impl<T: LivingEntity> MobSensor<T> {
    /// Scans every `scan_rate` ticks; while `ready_test` holds, a nearby entity passing
    /// `mob_test` sets `to_set` for `memory_time_to_live` brain ticks.
    #[must_use]
    pub const fn new(
        scan_rate: i32,
        mob_test: fn(&T, &dyn LivingEntity) -> bool,
        ready_test: fn(&T) -> bool,
        to_set: &'static MemoryModuleType<bool>,
        memory_time_to_live: i64,
    ) -> Self {
        Self {
            scan_rate,
            mob_test,
            ready_test,
            to_set,
            memory_time_to_live,
        }
    }

    /// Vanilla `checkForMobsNearby`.
    fn check_for_mobs_nearby(&self, body: &T) {
        let brain = body.living_base().brain();
        let Some(living_entities) = brain.get_memory(&memory::NEAREST_LIVING_ENTITIES) else {
            return;
        };
        let mob_present = living_entities.iter().any(|entity| {
            entity
                .living()
                .is_some_and(|living| (self.mob_test)(body, living))
        });
        if mob_present {
            brain.set_memory_with_expiry(self.to_set, true, self.memory_time_to_live);
        }
    }
}

impl<T: LivingEntity> Sensor<T> for MobSensor<T> {
    fn scan_rate(&self) -> i32 {
        self.scan_rate
    }

    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::NEAREST_LIVING_ENTITIES.key()]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &T) {
        if (self.ready_test)(body) {
            self.check_for_mobs_nearby(body);
        } else {
            body.living_base().brain().erase_memory(self.to_set);
        }
    }
}
