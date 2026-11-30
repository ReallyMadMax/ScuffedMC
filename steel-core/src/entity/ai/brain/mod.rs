//! Vanilla `Brain`: the memory-driven AI newer mobs use instead of goal selectors.
//!
//! The layout follows vanilla's packages: [`memory`] holds typed memory modules,
//! [`sensing`] the periodic sensors that fill them, [`behavior`] the behaviors that
//! [`Activity`] sets run, and [`Brain`] ties them together.
//!
//! Vanilla's `Brain<E>` is generic over the body. Steel splits it: every living
//! entity owns a non-generic [`Brain`] holding memories and activities, so
//! type-erased callers read memories as vanilla does through
//! `LivingEntity.getBrain()`. The body-typed sensors and behaviors a
//! [`BrainProvider`] builds are stored type-erased inside it, and the concrete body
//! is recovered by keyed downcasting when the brain ticks.
//!
//! Memories, activities and the behavior runtime sit behind separate locks:
//! behaviors may read and write memories and switch activities while the brain
//! ticks, but must not call [`Brain::tick`], [`Brain::stop_all`],
//! [`Brain::remove_all_behaviors`] or [`Brain::load`] on their own brain.

pub mod activity;
pub mod behavior;
pub mod memory;
mod runtime;
pub mod sensing;
#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use activity::{Activity, ActivityData};
pub use runtime::BrainProvider;
use runtime::{BrainLayout, ErasedBrainRuntime};
use rustc_hash::FxHashMap;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompound;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::{Downcast as _, Identifier};

use memory::{
    ErasedMemoryValue, MemoryKey, MemoryModuleType, MemorySlot, MemoryStatus, MemoryValue,
    NEVER_EXPIRE,
};

use crate::entity::SharedEntity;
use crate::world::World;

/// Vanilla `Brain.lastScheduleUpdate` before the first update.
const NEVER_SCHEDULED: i64 = -9999;
/// Vanilla `updateActivityFromSchedule` waits more than this many ticks between updates.
const SCHEDULE_UPDATE_INTERVAL: i64 = 20;
/// Vanilla `Brain.Packed` field holding the saved memories.
const MEMORIES_TAG: &str = "memories";
/// Vanilla `ExpirableValue` fields.
const VALUE_TAG: &str = "value";
const TTL_TAG: &str = "ttl";

/// A living entity's brain (vanilla `Brain`).
pub struct Brain {
    state: SyncMutex<BrainState>,
    runtime: SyncMutex<Option<Box<dyn ErasedBrainRuntime>>>,
}

impl Brain {
    /// An empty brain with no memories, sensors or behaviors (vanilla `new Brain<>()`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SyncMutex::new(BrainState::new(BrainLayout::default())),
            runtime: SyncMutex::new(None),
        }
    }

    fn install(&self, layout: BrainLayout, runtime: Box<dyn ErasedBrainRuntime>) {
        *self.state.lock() = BrainState::new(layout);
        *self.runtime.lock() = Some(runtime);
    }

    /// Forgets expired memories, ticks sensors, then starts and ticks behaviors
    /// (vanilla `Brain.tick`). `entity` must be the body the brain was built for.
    pub fn tick(&self, world: &Arc<World>, entity: &SharedEntity) {
        let mut runtime = self.runtime.lock();
        let Some(runtime) = runtime.as_mut() else {
            return;
        };
        self.forget_outdated_memories();
        runtime.tick(self, world, entity);
    }

    /// Whether the brain is in the middle of [`Self::tick`], so its behaviors are running
    /// and it must not be stopped or rebuilt until the tick returns.
    #[must_use]
    pub fn is_ticking(&self) -> bool {
        self.runtime.try_lock().is_none()
    }

    /// Stops every running behavior (vanilla `Brain.stopAll`).
    pub fn stop_all(&self, world: &Arc<World>, entity: &SharedEntity) {
        if let Some(runtime) = self.runtime.lock().as_mut() {
            runtime.stop_all(world, entity);
        }
    }

    /// Drops every behavior (vanilla `Brain.removeAllBehaviors`).
    pub fn remove_all_behaviors(&self) {
        if let Some(runtime) = self.runtime.lock().as_mut() {
            runtime.remove_all_behaviors();
        }
        self.state.lock().has_behaviors = false;
    }

    /// Whether this brain has no memories, sensors or behaviors (vanilla `isBrainDead`).
    #[must_use]
    pub fn is_brain_dead(&self) -> bool {
        let state = self.state.lock();
        state.memories.is_empty() && !state.has_sensors && !state.has_behaviors
    }

    fn forget_outdated_memories(&self) {
        for (_, slot) in self.state.lock().memories.iter_mut() {
            slot.tick();
        }
    }

    /// Whether `memory` is registered and holds a value.
    #[must_use]
    pub fn has_memory_value(&self, memory: impl Into<MemoryKey>) -> bool {
        self.check_memory(memory, MemoryStatus::ValuePresent)
    }

    /// Whether `memory` is registered and matches `status` (vanilla `checkMemory`).
    #[must_use]
    pub fn check_memory(&self, memory: impl Into<MemoryKey>, status: MemoryStatus) -> bool {
        self.state.lock().check_memory(memory.into(), status)
    }

    /// Whether every `(memory, status)` requirement holds.
    #[must_use]
    pub fn check_memories(&self, conditions: &[(MemoryKey, MemoryStatus)]) -> bool {
        let state = self.state.lock();
        conditions
            .iter()
            .all(|(memory, status)| state.check_memory(*memory, *status))
    }

    /// The value of `memory`, if it is registered and set.
    ///
    /// Vanilla throws for unregistered memories; no vanilla caller relies on that.
    #[must_use]
    pub fn get_memory<T: MemoryValue>(&self, memory: &'static MemoryModuleType<T>) -> Option<T> {
        self.get_memory_internal(memory).flatten()
    }

    /// `None` when `memory` is unregistered, otherwise its value (vanilla
    /// `getMemoryInternal`).
    #[must_use]
    #[expect(
        clippy::option_option,
        reason = "vanilla tells unregistered memories apart from registered empty ones"
    )]
    pub fn get_memory_internal<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
    ) -> Option<Option<T>> {
        let state = self.state.lock();
        let slot = state.memories.get(memory.key())?;
        Some(
            slot.value()
                .and_then(|value| value.downcast_ref::<T>())
                .cloned(),
        )
    }

    /// Whether `memory` holds a value matching `predicate` (vanilla `isMemoryValue`).
    #[must_use]
    pub fn is_memory_value<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
        predicate: impl FnOnce(&T) -> bool,
    ) -> bool {
        self.get_memory(memory)
            .is_some_and(|value| predicate(&value))
    }

    /// Brain ticks until `memory` expires, `i64::MAX` when it never does, or `None`
    /// when it is unregistered (vanilla `getTimeUntilExpiry`).
    #[must_use]
    pub fn time_until_expiry<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
    ) -> Option<i64> {
        self.state
            .lock()
            .memories
            .get(memory.key())
            .map(MemorySlot::time_to_live)
    }

    /// Stores `value` without expiry. Empty collections erase the memory, and
    /// unregistered memories are ignored (vanilla `setMemory`).
    pub fn set_memory<T: MemoryValue>(&self, memory: &'static MemoryModuleType<T>, value: T) {
        self.set_memory_internal(memory, Some(value), NEVER_EXPIRE);
    }

    /// Stores `value`, or erases the memory for `None`.
    pub fn set_memory_or_erase<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
        value: Option<T>,
    ) {
        self.set_memory_internal(memory, value, NEVER_EXPIRE);
    }

    /// Stores `value` until `time_to_live` more brain ticks have passed
    /// (vanilla `setMemoryWithExpiry`).
    pub fn set_memory_with_expiry<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
        value: T,
        time_to_live: i64,
    ) {
        self.set_memory_internal(memory, Some(value), time_to_live);
    }

    fn set_memory_internal<T: MemoryValue>(
        &self,
        memory: &'static MemoryModuleType<T>,
        value: Option<T>,
        time_to_live: i64,
    ) {
        let value = value
            .filter(|value| !value.is_empty_collection())
            .map(|value| -> Box<dyn ErasedMemoryValue> { Box::new(value) });
        self.state
            .lock()
            .set_erased(memory.key(), value, time_to_live);
    }

    /// Erases `memory` if it is registered.
    pub fn erase_memory(&self, memory: impl Into<MemoryKey>) {
        self.state.lock().erase(memory.into());
    }

    /// Erases every memory (vanilla `clearMemories`).
    pub fn clear_memories(&self) {
        for (_, slot) in self.state.lock().memories.iter_mut() {
            slot.clear();
        }
    }

    /// Sets the activities that stay active alongside every other one.
    pub fn set_core_activities(&self, activities: &[Activity]) {
        self.state.lock().core_activities = activities.to_vec();
    }

    /// Sets the activity [`Self::use_default_activity`] switches to.
    pub fn set_default_activity(&self, activity: Activity) {
        self.state.lock().default_activity = activity;
    }

    /// Switches to the default activity.
    pub fn use_default_activity(&self) {
        let mut state = self.state.lock();
        let activity = state.default_activity;
        state.set_active_activity(activity);
    }

    /// Switches to `activity` if its requirements hold, otherwise to the default.
    pub fn set_active_activity_if_possible(&self, activity: Activity) {
        let mut state = self.state.lock();
        let activity = if state.activity_requirements_are_met(activity) {
            activity
        } else {
            state.default_activity
        };
        state.set_active_activity(activity);
    }

    /// Switches to the first of `activities` whose requirements hold; stays put when
    /// none do.
    pub fn set_active_activity_to_first_valid(&self, activities: &[Activity]) {
        let mut state = self.state.lock();
        if let Some(activity) = activities
            .iter()
            .copied()
            .find(|activity| state.activity_requirements_are_met(*activity))
        {
            state.set_active_activity(activity);
        }
    }

    /// Vanilla `setSchedule`: the activity environment attribute, e.g.
    /// `minecraft:gameplay/villager_activity`, the brain follows.
    pub fn set_schedule(&self, attribute: &'static str) {
        self.state.lock().schedule = Some(attribute);
    }

    /// Vanilla `updateActivityFromSchedule`: at most once a second, switches to the
    /// scheduled activity at the body's position unless it is already active.
    pub fn update_activity_from_schedule(&self, world: &World, game_time: i64) {
        let schedule = {
            let mut state = self.state.lock();
            if game_time - state.last_schedule_update <= SCHEDULE_UPDATE_INTERVAL {
                return;
            }
            state.last_schedule_update = game_time;
            state.schedule
        };
        let scheduled = schedule.map_or(Activity::IDLE, |attribute| {
            world.activity_attribute(attribute)
        });
        if !self.is_active(scheduled) {
            self.set_active_activity_if_possible(scheduled);
        }
    }

    /// Whether `activity` is active.
    #[must_use]
    pub fn is_active(&self, activity: Activity) -> bool {
        self.state.lock().active_activities.contains(&activity)
    }

    /// The active activity that is not a core activity.
    #[must_use]
    pub fn active_non_core_activity(&self) -> Option<Activity> {
        let state = self.state.lock();
        state
            .active_activities
            .iter()
            .copied()
            .find(|activity| !state.core_activities.contains(activity))
    }

    /// Every active activity.
    #[must_use]
    pub fn active_activities(&self) -> Vec<Activity> {
        self.state.lock().active_activities.clone()
    }

    /// The saved form (vanilla `Brain.pack`): `{memories: {<id>: {value, ttl?}}}`
    /// holding the set memories that have a codec.
    #[must_use]
    pub fn pack(&self) -> NbtCompound {
        let state = self.state.lock();
        let mut memories = NbtCompound::new();
        for (memory, slot) in state.memories.iter() {
            let Some(value) = slot
                .value()
                .and_then(|value| memory.module_type().encode(value))
            else {
                continue;
            };
            let mut entry = NbtCompound::new();
            entry.insert(VALUE_TAG, value);
            if slot.can_expire() {
                entry.insert(TTL_TAG, NbtTag::Long(slot.time_to_live()));
            }
            memories.insert(memory.id().to_string(), NbtTag::Compound(entry));
        }

        let mut packed = NbtCompound::new();
        packed.insert(MEMORIES_TAG, NbtTag::Compound(memories));
        packed
    }

    /// Rebuilds this brain from its provider and restores the saved memories
    /// (vanilla `makeBrain(packed)` on load).
    ///
    /// Entries for unknown, unregistered or codec-less memories, or with values that
    /// do not parse, are skipped as vanilla's partial decode does. A `ttl` that does
    /// not parse counts as absent.
    pub fn load(&self, nbt: BorrowedNbtCompound<'_, '_>) {
        let Some(saved_memories) = nbt.compound(MEMORIES_TAG) else {
            return;
        };

        let rebuilt = self
            .runtime
            .lock()
            .as_ref()
            .map(|runtime| runtime.rebuild());
        match rebuilt {
            Some((layout, runtime)) => self.install(layout, runtime),
            None => *self.state.lock() = BrainState::new(BrainLayout::default()),
        }

        let mut state = self.state.lock();
        for (key, entry) in saved_memories.iter() {
            let Ok(id) = key.to_str().parse::<Identifier>() else {
                continue;
            };
            let Some(memory) = state.memories.find_by_id(&id) else {
                continue;
            };
            let Some(entry) = entry.compound() else {
                continue;
            };
            let Some(value) = entry
                .get(VALUE_TAG)
                .and_then(|value| memory.module_type().decode(&value))
            else {
                continue;
            };
            let time_to_live = entry
                .get(TTL_TAG)
                .and_then(|ttl| ttl.codec_i64())
                .unwrap_or(NEVER_EXPIRE);
            state.set_erased(memory, Some(value), time_to_live);
        }
    }
}

impl Default for Brain {
    fn default() -> Self {
        Self::new()
    }
}

/// Memories and activities, guarded together because activity switches read and
/// erase memories.
struct BrainState {
    memories: MemoryMap,
    activity_requirements: FxHashMap<Activity, Vec<(MemoryKey, MemoryStatus)>>,
    activity_memories_to_erase_when_stopped: FxHashMap<Activity, Vec<MemoryKey>>,
    core_activities: Vec<Activity>,
    active_activities: Vec<Activity>,
    default_activity: Activity,
    /// Vanilla `schedule`: the environment attribute naming the scheduled activity.
    schedule: Option<&'static str>,
    /// Vanilla `lastScheduleUpdate`.
    last_schedule_update: i64,
    has_sensors: bool,
    has_behaviors: bool,
}

impl BrainState {
    /// The state of a freshly constructed vanilla brain.
    fn new(layout: BrainLayout) -> Self {
        let mut memories = MemoryMap::default();
        for memory in layout.memories {
            memories.register(memory);
        }

        let mut activity_requirements = FxHashMap::default();
        let mut activity_memories_to_erase_when_stopped = FxHashMap::default();
        for activity in layout.activities {
            activity_requirements.insert(activity.activity, activity.conditions);
            if !activity.memories_to_erase_when_stopped.is_empty() {
                activity_memories_to_erase_when_stopped
                    .insert(activity.activity, activity.memories_to_erase_when_stopped);
            }
        }

        let mut state = Self {
            memories,
            activity_requirements,
            activity_memories_to_erase_when_stopped,
            core_activities: vec![Activity::CORE],
            active_activities: Vec::new(),
            default_activity: Activity::IDLE,
            schedule: None,
            last_schedule_update: NEVER_SCHEDULED,
            has_sensors: layout.has_sensors,
            has_behaviors: layout.has_behaviors,
        };
        let default_activity = state.default_activity;
        state.set_active_activity(default_activity);
        state
    }

    fn check_memory(&self, memory: MemoryKey, status: MemoryStatus) -> bool {
        let Some(slot) = self.memories.get(memory) else {
            return false;
        };
        match status {
            MemoryStatus::Registered => true,
            MemoryStatus::ValuePresent => slot.has_value(),
            MemoryStatus::ValueAbsent => !slot.has_value(),
        }
    }

    fn set_erased(
        &mut self,
        memory: MemoryKey,
        value: Option<Box<dyn ErasedMemoryValue>>,
        time_to_live: i64,
    ) {
        let Some(slot) = self.memories.get_mut(memory) else {
            return;
        };
        match value {
            Some(value) => slot.set(value, time_to_live),
            None => slot.clear(),
        }
    }

    fn erase(&mut self, memory: MemoryKey) {
        if let Some(slot) = self.memories.get_mut(memory) {
            slot.clear();
        }
    }

    fn activity_requirements_are_met(&self, activity: Activity) -> bool {
        self.activity_requirements
            .get(&activity)
            .is_some_and(|requirements| {
                requirements
                    .iter()
                    .all(|(memory, status)| self.check_memory(*memory, *status))
            })
    }

    fn set_active_activity(&mut self, activity: Activity) {
        if self.active_activities.contains(&activity) {
            return;
        }

        self.erase_memories_for_other_activities_than(activity);
        self.active_activities.clear();
        for core in &self.core_activities {
            if !self.active_activities.contains(core) {
                self.active_activities.push(*core);
            }
        }
        if !self.active_activities.contains(&activity) {
            self.active_activities.push(activity);
        }
    }

    fn erase_memories_for_other_activities_than(&mut self, activity: Activity) {
        let erased: Vec<MemoryKey> = self
            .active_activities
            .iter()
            .filter(|old_activity| **old_activity != activity)
            .filter_map(|old_activity| {
                self.activity_memories_to_erase_when_stopped
                    .get(old_activity)
            })
            .flatten()
            .copied()
            .collect();
        for memory in erased {
            self.erase(memory);
        }
    }
}

/// Registered memory slots in registration order, so saves are deterministic.
#[derive(Default)]
struct MemoryMap {
    slots: Vec<(MemoryKey, MemorySlot)>,
    index: FxHashMap<MemoryKey, usize>,
}

impl MemoryMap {
    fn register(&mut self, memory: MemoryKey) {
        if self.index.contains_key(&memory) {
            return;
        }
        self.index.insert(memory, self.slots.len());
        self.slots.push((memory, MemorySlot::new()));
    }

    fn get(&self, memory: MemoryKey) -> Option<&MemorySlot> {
        self.index.get(&memory).map(|index| &self.slots[*index].1)
    }

    fn get_mut(&mut self, memory: MemoryKey) -> Option<&mut MemorySlot> {
        self.index
            .get(&memory)
            .map(|index| &mut self.slots[*index].1)
    }

    fn find_by_id(&self, id: &Identifier) -> Option<MemoryKey> {
        self.slots
            .iter()
            .map(|(memory, _)| *memory)
            .find(|memory| memory.can_serialize() && memory.id() == id)
    }

    const fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn iter(&self) -> impl Iterator<Item = &(MemoryKey, MemorySlot)> {
        self.slots.iter()
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = &mut (MemoryKey, MemorySlot)> {
        self.slots.iter_mut()
    }
}
