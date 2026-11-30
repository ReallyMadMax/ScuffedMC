use std::sync::Arc;

use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, MemoryModuleType};
use crate::world::World;

/// Remembers the closest visible living entity matching a predicate
/// (vanilla abstract `NearestVisibleLivingEntitySensor`).
///
/// Implementors' [`Sensor`](super::Sensor) impls delegate to [`Self::requires_nearest_visible`]
/// and [`Self::tick_nearest_visible`], vanilla's `requires` and `doTick`.
pub trait NearestVisibleLivingEntitySensor<E: LivingEntity>: Send + Sync {
    /// Whether `body` should remember `entity`.
    fn is_matching_entity(&self, world: &World, body: &E, entity: &LivingEntityHandle) -> bool;

    /// The memory holding the closest match.
    fn memory_to_set(&self) -> &'static MemoryModuleType<LivingEntityHandle>;

    /// The memories written and read by the base sensor.
    fn requires_nearest_visible(&self) -> Vec<MemoryKey> {
        vec![
            self.memory_to_set().key(),
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
        ]
    }

    /// Stores the closest visible match, or erases the memory when none matches.
    fn tick_nearest_visible(&self, world: &Arc<World>, body: &E) {
        let brain = body.living_base().brain();
        let nearest = brain
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .and_then(|visible| {
                visible.find_closest(body, |entity| self.is_matching_entity(world, body, entity))
            });
        brain.set_memory_or_erase(self.memory_to_set(), nearest);
    }
}
