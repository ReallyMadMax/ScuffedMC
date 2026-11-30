use std::sync::Arc;

use rustc_hash::FxHashMap;
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use super::entities::{LivingEntityHandle, LivingEntityList};
use super::value::MemoryValue;
use crate::entity::ai::brain::sensing;
use crate::entity::{Entity, LivingEntity};

/// The living entities a sensor found nearby, with their visibility tested lazily
/// (vanilla `NearestVisibleLivingEntities`).
///
/// Vanilla captures the level and the sensing body in its line-of-sight predicate.
/// Only the owning brain reads this memory, so Steel takes the body at query time
/// instead and tests in the body's current level; results are cached per entity
/// for the memory's lifetime as in vanilla.
#[derive(Clone)]
pub struct NearestVisibleLivingEntities {
    nearby_entities: LivingEntityList,
    line_of_sight: Arc<SyncMutex<FxHashMap<i32, bool>>>,
}

impl NearestVisibleLivingEntities {
    /// Wraps the distance-sorted `nearby_entities`.
    #[must_use]
    pub fn new(nearby_entities: LivingEntityList) -> Self {
        Self {
            nearby_entities,
            line_of_sight: Arc::default(),
        }
    }

    /// No nearby entities; every query fails.
    #[must_use]
    pub fn empty() -> Self {
        Self::new(LivingEntityList::new(Vec::new()))
    }

    /// The nearby entities regardless of visibility.
    #[must_use]
    pub fn nearby_entities(&self) -> &[LivingEntityHandle] {
        &self.nearby_entities
    }

    /// The closest visible entity matching `filter`.
    pub fn find_closest(
        &self,
        body: &dyn LivingEntity,
        mut filter: impl FnMut(&LivingEntityHandle) -> bool,
    ) -> Option<LivingEntityHandle> {
        self.nearby_entities
            .iter()
            .find(|entity| filter(entity) && self.is_visible(body, entity))
            .cloned()
    }

    /// Every visible entity matching `filter`, closest first.
    pub fn find_all(
        &self,
        body: &dyn LivingEntity,
        mut filter: impl FnMut(&LivingEntityHandle) -> bool,
    ) -> Vec<LivingEntityHandle> {
        self.nearby_entities
            .iter()
            .filter(|entity| filter(entity) && self.is_visible(body, entity))
            .cloned()
            .collect()
    }

    /// Whether `target` is nearby and visible.
    #[must_use]
    pub fn contains(&self, body: &dyn LivingEntity, target: &dyn Entity) -> bool {
        self.nearby_entities
            .iter()
            .find(|entity| entity.is(target))
            .is_some_and(|entity| self.is_visible(body, entity))
    }

    /// Whether any visible entity matches `filter`.
    pub fn contains_matching(
        &self,
        body: &dyn LivingEntity,
        mut filter: impl FnMut(&LivingEntityHandle) -> bool,
    ) -> bool {
        self.nearby_entities
            .iter()
            .any(|entity| filter(entity) && self.is_visible(body, entity))
    }

    fn is_visible(&self, body: &dyn LivingEntity, entity: &LivingEntityHandle) -> bool {
        let id = entity.id();
        if let Some(&visible) = self.line_of_sight.lock().get(&id) {
            return visible;
        }

        // Computed outside the cache lock: the test reads the body's brain and sensing.
        let visible = match (body.level(), entity.living()) {
            (Some(world), Some(target)) => sensing::is_entity_targetable(&world, body, target),
            _ => false,
        };
        *self.line_of_sight.lock().entry(id).or_insert(visible)
    }
}

// SAFETY: The owner-scoped type key uniquely identifies NearestVisibleLivingEntities.
unsafe impl DowncastType for NearestVisibleLivingEntities {
    const TYPE_KEY: DowncastTypeKey =
        DowncastTypeKey::new("steel:brain_memory/nearest_visible_living_entities");
}

impl MemoryValue for NearestVisibleLivingEntities {}
