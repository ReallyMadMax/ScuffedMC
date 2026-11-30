//! The body-typed half of a brain: sensors and prioritized behaviors.

use std::collections::BTreeMap;
use std::sync::Arc;

use steel_utils::{Downcast as _, DowncastType};

use super::Brain;
use super::activity::{Activity, ActivityData};
use super::behavior::{BehaviorContext, BehaviorControl, BehaviorStatus};
use super::memory::{MemoryKey, MemoryStatus};
use super::sensing::{SensorTicker, SensorType};
use crate::entity::{LivingEntity, SharedEntity};
use crate::world::World;

/// Vanilla's `Maps.newHashMap()` initial table size.
const JAVA_HASH_MAP_DEFAULT_CAPACITY: usize = 16;
/// Vanilla's `HashMap` load factor, as numerator over denominator.
const JAVA_HASH_MAP_LOAD_FACTOR: (usize, usize) = (3, 4);

/// Creates a mob's brain (vanilla `Brain.Provider`).
///
/// Vanilla's activity supplier receives the body; Steel behaviors receive the body on
/// every call instead, so the supplier takes no arguments.
pub struct BrainProvider<E: 'static> {
    memory_types: &'static [MemoryKey],
    sensor_types: &'static [SensorType<E>],
    activities: fn() -> Vec<ActivityData<E>>,
}

impl<E: LivingEntity + DowncastType> BrainProvider<E> {
    /// A provider registering the memories its sensors and behaviors use.
    #[must_use]
    pub const fn new(
        sensor_types: &'static [SensorType<E>],
        activities: fn() -> Vec<ActivityData<E>>,
    ) -> Self {
        Self::with_memories(&[], sensor_types, activities)
    }

    /// Like [`Self::new`], also registering `memory_types` (vanilla's deprecated
    /// three-argument `Brain.provider`).
    #[must_use]
    pub const fn with_memories(
        memory_types: &'static [MemoryKey],
        sensor_types: &'static [SensorType<E>],
        activities: fn() -> Vec<ActivityData<E>>,
    ) -> Self {
        Self {
            memory_types,
            sensor_types,
            activities,
        }
    }

    /// Replaces `brain` with a fresh one from this provider: all memories empty, the
    /// default activity active, and new sensors and behaviors (vanilla `makeBrain`).
    pub fn make_brain(&'static self, brain: &Brain) {
        let (layout, runtime) = self.build();
        brain.install(layout, Box::new(runtime));
    }

    fn build(&'static self) -> (BrainLayout, BrainRuntime<E>) {
        let mut layout = BrainLayout::default();
        layout.memories.extend_from_slice(self.memory_types);

        let sensors: Vec<SensorTicker<E>> = self
            .sensor_types
            .iter()
            .map(|sensor_type| SensorTicker::randomly_delayed(sensor_type.create()))
            .collect();
        for sensor in &sensors {
            layout.memories.extend(sensor.requires());
        }

        let mut runtime = BrainRuntime {
            provider: self,
            sensors,
            behaviors_by_priority: BTreeMap::new(),
            next_group_insertion: 0,
        };
        for activity in (self.activities)() {
            runtime.add_activity(activity, &mut layout);
        }
        layout.has_sensors = !runtime.sensors.is_empty();
        layout.has_behaviors = !runtime.behaviors_by_priority.is_empty();
        (layout, runtime)
    }
}

/// What a freshly built brain registers.
#[derive(Default)]
pub(super) struct BrainLayout {
    pub(super) memories: Vec<MemoryKey>,
    pub(super) activities: Vec<ActivityLayout>,
    pub(super) has_sensors: bool,
    pub(super) has_behaviors: bool,
}

pub(super) struct ActivityLayout {
    pub(super) activity: Activity,
    pub(super) conditions: Vec<(MemoryKey, MemoryStatus)>,
    pub(super) memories_to_erase_when_stopped: Vec<MemoryKey>,
}

/// The type-erased sensors and behaviors a [`Brain`] owns.
pub(super) trait ErasedBrainRuntime: Send + Sync {
    /// Runs one vanilla `Brain.tick` after `brain` has forgotten outdated memories.
    fn tick(&mut self, brain: &Brain, world: &Arc<World>, entity: &SharedEntity);

    /// Stops every running behavior (vanilla `Brain.stopAll`).
    fn stop_all(&mut self, world: &Arc<World>, entity: &SharedEntity);

    /// Vanilla `Brain.removeAllBehaviors`.
    fn remove_all_behaviors(&mut self);

    /// A fresh layout and runtime from the same provider.
    fn rebuild(&self) -> (BrainLayout, Box<dyn ErasedBrainRuntime>);
}

/// The behaviors one activity runs at one priority.
struct ActivityBehaviors<E: ?Sized> {
    activity: Activity,
    first_insertion: usize,
    behaviors: Vec<Box<dyn BehaviorControl<E>>>,
}

struct BrainRuntime<E: 'static> {
    provider: &'static BrainProvider<E>,
    sensors: Vec<SensorTicker<E>>,
    /// Vanilla `availableBehaviorsByPriority`: ascending priorities, each holding
    /// its activities in vanilla `HashMap` iteration order.
    behaviors_by_priority: BTreeMap<i32, Vec<ActivityBehaviors<E>>>,
    next_group_insertion: usize,
}

impl<E: LivingEntity + DowncastType> BrainRuntime<E> {
    /// Vanilla `Brain.addActivity`.
    fn add_activity(&mut self, data: ActivityData<E>, layout: &mut BrainLayout) {
        let ActivityData {
            activity,
            behaviors,
            conditions,
            memories_to_erase_when_stopped,
        } = data;
        layout.activities.push(ActivityLayout {
            activity,
            conditions,
            memories_to_erase_when_stopped,
        });

        for (priority, behavior) in behaviors {
            layout.memories.extend(behavior.required_memories());
            let groups = self.behaviors_by_priority.entry(priority).or_default();
            if let Some(group) = groups.iter_mut().find(|group| group.activity == activity) {
                group.behaviors.push(behavior);
                continue;
            }

            groups.push(ActivityBehaviors {
                activity,
                first_insertion: self.next_group_insertion,
                behaviors: vec![behavior],
            });
            self.next_group_insertion += 1;
            let len = groups.len();
            groups.sort_by_key(|group| {
                (
                    java_hash_map_bucket(group.activity.java_hash_code(), len),
                    group.first_insertion,
                )
            });
        }
    }

    fn behaviors_mut(&mut self) -> impl Iterator<Item = &mut Box<dyn BehaviorControl<E>>> {
        self.behaviors_by_priority
            .values_mut()
            .flatten()
            .flat_map(|group| group.behaviors.iter_mut())
    }

    fn start_each_non_running_behavior(&mut self, brain: &Brain, ctx: &BehaviorContext<'_, E>) {
        for group in self.behaviors_by_priority.values_mut().flatten() {
            if !brain.is_active(group.activity) {
                continue;
            }
            for behavior in &mut group.behaviors {
                if behavior.status() == BehaviorStatus::Stopped {
                    behavior.try_start(ctx);
                }
            }
        }
    }

    /// Ticks every behavior that was running when the phase began, including those
    /// of activities that are no longer active.
    fn tick_each_running_behavior(&mut self, ctx: &BehaviorContext<'_, E>) {
        let running: Vec<bool> = self
            .behaviors_mut()
            .map(|behavior| behavior.status() == BehaviorStatus::Running)
            .collect();
        for (behavior, was_running) in self.behaviors_mut().zip(running) {
            if was_running {
                behavior.tick_or_stop(ctx);
            }
        }
    }
}

impl<E: LivingEntity + DowncastType> ErasedBrainRuntime for BrainRuntime<E> {
    fn tick(&mut self, brain: &Brain, world: &Arc<World>, entity: &SharedEntity) {
        let body = entity.as_ref().downcast_ref::<E>();
        debug_assert!(
            body.is_some(),
            "a brain must be ticked with the body it was built for"
        );
        let Some(body) = body else {
            return;
        };

        for sensor in &mut self.sensors {
            sensor.tick(world, body);
        }
        let ctx = BehaviorContext {
            world,
            body,
            entity,
            game_time: world.game_time(),
        };
        self.start_each_non_running_behavior(brain, &ctx);
        self.tick_each_running_behavior(&ctx);
    }

    fn stop_all(&mut self, world: &Arc<World>, entity: &SharedEntity) {
        let Some(body) = entity.as_ref().downcast_ref::<E>() else {
            return;
        };
        let game_time = body
            .level()
            .map_or_else(|| world.game_time(), |level| level.game_time());
        let ctx = BehaviorContext {
            world,
            body,
            entity,
            game_time,
        };
        for behavior in self.behaviors_mut() {
            if behavior.status() == BehaviorStatus::Running {
                behavior.do_stop(&ctx);
            }
        }
    }

    fn remove_all_behaviors(&mut self) {
        self.behaviors_by_priority.clear();
    }

    fn rebuild(&self) -> (BrainLayout, Box<dyn ErasedBrainRuntime>) {
        let (layout, runtime) = self.provider.build();
        (layout, Box::new(runtime))
    }
}

/// The bucket a key lands in within a Java `HashMap` of default capacity holding
/// `len` entries; iteration visits buckets in order, each in insertion order.
const fn java_hash_map_bucket(hash_code: i32, len: usize) -> usize {
    let (numerator, denominator) = JAVA_HASH_MAP_LOAD_FACTOR;
    let mut capacity = JAVA_HASH_MAP_DEFAULT_CAPACITY;
    while len * denominator > capacity * numerator {
        capacity *= 2;
    }
    let hash = hash_code as u32;
    let spread = hash ^ (hash >> 16);
    spread as usize & (capacity - 1)
}

#[cfg(test)]
mod tests {
    use super::java_hash_map_bucket;
    use crate::entity::ai::brain::Activity;

    #[test]
    fn activity_groups_follow_java_hash_map_order() {
        // Java's `HashMap` puts "fight" in bucket 14 and "idle" in bucket 5, so a
        // priority holding both iterates idle first whatever the insertion order.
        let fight = java_hash_map_bucket(Activity::FIGHT.java_hash_code(), 2);
        let idle = java_hash_map_bucket(Activity::IDLE.java_hash_code(), 2);
        assert_eq!((fight, idle), (14, 5));
    }
}
