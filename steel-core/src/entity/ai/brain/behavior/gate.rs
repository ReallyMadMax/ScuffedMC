//! Vanilla `GateBehavior`, `RunOne` and `ShufflingList`.

use super::{BehaviorContext, BehaviorControl, BehaviorStatus};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{MemoryKey, MemoryStatus};

/// How a gate orders its children before starting them (vanilla `GateBehavior.OrderPolicy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderPolicy {
    Ordered,
    Shuffled,
}

/// Which children a gate starts (vanilla `GateBehavior.RunningPolicy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunningPolicy {
    /// Starts the first stopped child that can start.
    RunOne,
    /// Tries to start every stopped child.
    TryAll,
}

/// A behavior that starts and ticks child behaviors (vanilla `GateBehavior`).
pub struct GateBehavior<E: ?Sized> {
    entry_condition: Vec<(MemoryKey, MemoryStatus)>,
    exit_erased_memories: Vec<MemoryKey>,
    order_policy: OrderPolicy,
    running_policy: RunningPolicy,
    behaviors: ShufflingList<Box<dyn BehaviorControl<E>>>,
    status: BehaviorStatus,
}

impl<E: ?Sized> GateBehavior<E> {
    /// A gate over weighted `behaviors`.
    #[must_use]
    pub fn new(
        entry_condition: Vec<(MemoryKey, MemoryStatus)>,
        exit_erased_memories: Vec<MemoryKey>,
        order_policy: OrderPolicy,
        running_policy: RunningPolicy,
        behaviors: Vec<(Box<dyn BehaviorControl<E>>, i32)>,
    ) -> Self {
        let mut list = ShufflingList::new();
        for (behavior, weight) in behaviors {
            list.add(behavior, weight);
        }
        Self {
            entry_condition,
            exit_erased_memories,
            order_policy,
            running_policy,
            behaviors: list,
            status: BehaviorStatus::Stopped,
        }
    }

    /// Vanilla `RunOne`: shuffles the weighted children and starts the first that can.
    #[doc(alias = "RunOne")]
    #[must_use]
    pub fn run_one(behaviors: Vec<(Box<dyn BehaviorControl<E>>, i32)>) -> Self {
        Self::new(
            Vec::new(),
            Vec::new(),
            OrderPolicy::Shuffled,
            RunningPolicy::RunOne,
            behaviors,
        )
    }
}

impl<E: LivingEntity + ?Sized> BehaviorControl<E> for GateBehavior<E> {
    fn status(&self) -> BehaviorStatus {
        self.status
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        let mut memories: Vec<MemoryKey> = self
            .entry_condition
            .iter()
            .map(|(memory, _)| *memory)
            .collect();
        for behavior in self.behaviors.iter() {
            memories.extend(behavior.required_memories());
        }
        memories
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        if !ctx.brain().check_memories(&self.entry_condition) {
            return false;
        }

        self.status = BehaviorStatus::Running;
        if self.order_policy == OrderPolicy::Shuffled {
            self.behaviors.shuffle();
        }
        let mut stopped = self
            .behaviors
            .iter_mut()
            .filter(|behavior| behavior.status() == BehaviorStatus::Stopped);
        match self.running_policy {
            RunningPolicy::RunOne => {
                let _started = stopped.any(|behavior| behavior.try_start(ctx));
            }
            RunningPolicy::TryAll => {
                for behavior in stopped {
                    behavior.try_start(ctx);
                }
            }
        }
        true
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        for behavior in self.behaviors.iter_mut() {
            if behavior.status() == BehaviorStatus::Running {
                behavior.tick_or_stop(ctx);
            }
        }
        if self
            .behaviors
            .iter()
            .all(|behavior| behavior.status() != BehaviorStatus::Running)
        {
            self.do_stop(ctx);
        }
    }

    fn do_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.status = BehaviorStatus::Stopped;
        for behavior in self.behaviors.iter_mut() {
            if behavior.status() == BehaviorStatus::Running {
                behavior.do_stop(ctx);
            }
        }
        let brain = ctx.brain();
        for memory in &self.exit_erased_memories {
            brain.erase_memory(*memory);
        }
    }
}

/// A weighted list reordered by weighted random sampling (vanilla `ShufflingList`).
///
/// Vanilla gives each list its own unseeded random source; Steel uses its runtime RNG.
pub struct ShufflingList<U> {
    entries: Vec<WeightedEntry<U>>,
}

struct WeightedEntry<U> {
    data: U,
    weight: i32,
    rand_weight: f64,
}

impl<U> ShufflingList<U> {
    /// An empty list.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Appends `data` with `weight`.
    pub fn add(&mut self, data: U, weight: i32) -> &mut Self {
        self.entries.push(WeightedEntry {
            data,
            weight,
            rand_weight: 0.0,
        });
        self
    }

    /// Sorts the entries by `-random^(1/weight)`, so heavier entries tend to come first.
    pub fn shuffle(&mut self) -> &mut Self {
        for entry in &mut self.entries {
            let exponent = 1.0_f32 / entry.weight as f32;
            entry.rand_weight = -f64::from(rand::random::<f32>()).powf(f64::from(exponent));
        }
        self.entries
            .sort_by(|left, right| left.rand_weight.total_cmp(&right.rand_weight));
        self
    }

    /// The entries in their current order.
    pub fn iter(&self) -> impl Iterator<Item = &U> {
        self.entries.iter().map(|entry| &entry.data)
    }

    /// The entries in their current order, mutably.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut U> {
        self.entries.iter_mut().map(|entry| &mut entry.data)
    }
}

impl<U> Default for ShufflingList<U> {
    fn default() -> Self {
        Self::new()
    }
}
