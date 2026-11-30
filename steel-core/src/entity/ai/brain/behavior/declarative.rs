//! Vanilla's declarative `BehaviorBuilder`, `MemoryCondition` and `MemoryAccessor`.
//!
//! Vanilla composes an applicative over memory conditions whose trigger runs
//! every tick while the behavior is stopped. Steel keeps those semantics with a
//! tuple of [`MemoryCondition`]s bound in order before the trigger runs: an
//! unregistered memory or an unmet status skips the trigger, and each accessor
//! holds the value it saw when bound, like vanilla's `MemoryAccessor`.

use super::{BehaviorContext, BehaviorControl, BehaviorStatus};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::Brain;
use crate::entity::ai::brain::memory::{MemoryKey, MemoryModuleType, MemoryStatus, MemoryValue};

/// One memory requirement of a declarative behavior (vanilla `MemoryCondition`).
pub trait MemoryCondition: Send + Sync {
    /// What the trigger receives once the condition holds (vanilla `MemoryAccessor`).
    type Accessor;

    fn memory(&self) -> MemoryKey;

    fn status(&self) -> MemoryStatus;

    /// Binds the accessor, or returns `None` when the memory is unregistered or the
    /// status does not hold.
    fn bind(&self, brain: &Brain) -> Option<Self::Accessor>;
}

/// Requires a value (vanilla `i.present(memory)`).
#[must_use]
pub const fn present<T: MemoryValue>(memory: &'static MemoryModuleType<T>) -> Present<T> {
    Present(memory)
}

/// Requires no value (vanilla `i.absent(memory)`).
#[must_use]
pub const fn absent<T: MemoryValue>(memory: &'static MemoryModuleType<T>) -> Absent<T> {
    Absent(memory)
}

/// Requires only registration (vanilla `i.registered(memory)`).
#[must_use]
pub const fn registered<T: MemoryValue>(memory: &'static MemoryModuleType<T>) -> Registered<T> {
    Registered(memory)
}

/// See [`present`].
pub struct Present<T: MemoryValue>(&'static MemoryModuleType<T>);

/// See [`absent`].
pub struct Absent<T: MemoryValue>(&'static MemoryModuleType<T>);

/// See [`registered`].
pub struct Registered<T: MemoryValue>(&'static MemoryModuleType<T>);

impl<T: MemoryValue> MemoryCondition for Present<T> {
    type Accessor = PresentMemory<T>;

    fn memory(&self) -> MemoryKey {
        self.0.key()
    }

    fn status(&self) -> MemoryStatus {
        MemoryStatus::ValuePresent
    }

    fn bind(&self, brain: &Brain) -> Option<Self::Accessor> {
        let value = brain.get_memory_internal(self.0)??;
        Some(PresentMemory {
            memory: self.0,
            value,
        })
    }
}

impl<T: MemoryValue> MemoryCondition for Absent<T> {
    type Accessor = AbsentMemory<T>;

    fn memory(&self) -> MemoryKey {
        self.0.key()
    }

    fn status(&self) -> MemoryStatus {
        MemoryStatus::ValueAbsent
    }

    fn bind(&self, brain: &Brain) -> Option<Self::Accessor> {
        brain
            .get_memory_internal(self.0)?
            .is_none()
            .then_some(AbsentMemory { memory: self.0 })
    }
}

impl<T: MemoryValue> MemoryCondition for Registered<T> {
    type Accessor = RegisteredMemory<T>;

    fn memory(&self) -> MemoryKey {
        self.0.key()
    }

    fn status(&self) -> MemoryStatus {
        MemoryStatus::Registered
    }

    fn bind(&self, brain: &Brain) -> Option<Self::Accessor> {
        let value = brain.get_memory_internal(self.0)?;
        Some(RegisteredMemory {
            memory: self.0,
            value,
        })
    }
}

macro_rules! memory_accessor_writes {
    () => {
        /// Stores `value` (vanilla `MemoryAccessor.set`).
        pub fn set(&self, brain: &Brain, value: T) {
            brain.set_memory(self.memory, value);
        }

        /// Stores `value`, or erases the memory for `None` (vanilla `setOrErase`).
        pub fn set_or_erase(&self, brain: &Brain, value: Option<T>) {
            brain.set_memory_or_erase(self.memory, value);
        }

        /// Stores `value` for `time_to_live` brain ticks (vanilla `setWithExpiry`).
        pub fn set_with_expiry(&self, brain: &Brain, value: T, time_to_live: i64) {
            brain.set_memory_with_expiry(self.memory, value, time_to_live);
        }

        /// Erases the memory (vanilla `MemoryAccessor.erase`).
        pub fn erase(&self, brain: &Brain) {
            brain.erase_memory(self.memory);
        }
    };
}

/// A memory that held a value when the trigger was bound.
pub struct PresentMemory<T: MemoryValue> {
    memory: &'static MemoryModuleType<T>,
    value: T,
}

impl<T: MemoryValue> PresentMemory<T> {
    /// The value seen when bound (vanilla `i.get(accessor)`).
    #[must_use]
    pub const fn get(&self) -> &T {
        &self.value
    }

    /// Takes the value seen when bound.
    #[must_use]
    pub fn into_value(self) -> T {
        self.value
    }

    memory_accessor_writes!();
}

/// A memory that held no value when the trigger was bound.
pub struct AbsentMemory<T: MemoryValue> {
    memory: &'static MemoryModuleType<T>,
}

impl<T: MemoryValue> AbsentMemory<T> {
    memory_accessor_writes!();
}

/// A registered memory and the value, if any, it held when bound.
pub struct RegisteredMemory<T: MemoryValue> {
    memory: &'static MemoryModuleType<T>,
    value: Option<T>,
}

impl<T: MemoryValue> RegisteredMemory<T> {
    /// The value seen when bound (vanilla `i.tryGet(accessor)`).
    #[must_use]
    pub const fn try_get(&self) -> Option<&T> {
        self.value.as_ref()
    }

    memory_accessor_writes!();
}

/// An ordered group of memory conditions, bound first to last.
pub trait MemoryConditions: Send + Sync {
    type Accessors;

    fn memories(&self) -> Vec<MemoryKey>;

    fn bind(&self, brain: &Brain) -> Option<Self::Accessors>;
}

macro_rules! memory_conditions_tuple {
    ($($condition:ident),+) => {
        impl<$($condition: MemoryCondition),+> MemoryConditions for ($($condition,)+) {
            type Accessors = ($($condition::Accessor,)+);

            fn memories(&self) -> Vec<MemoryKey> {
                #[expect(non_snake_case, reason = "bindings are named after their type parameters")]
                let ($($condition,)+) = self;
                vec![$($condition.memory()),+]
            }

            fn bind(&self, brain: &Brain) -> Option<Self::Accessors> {
                #[expect(non_snake_case, reason = "bindings are named after their type parameters")]
                let ($($condition,)+) = self;
                Some(($($condition.bind(brain)?,)+))
            }
        }
    };
}

impl MemoryConditions for () {
    type Accessors = ();

    fn memories(&self) -> Vec<MemoryKey> {
        Vec::new()
    }

    fn bind(&self, _brain: &Brain) -> Option<Self::Accessors> {
        Some(())
    }
}

memory_conditions_tuple!(A);
memory_conditions_tuple!(A, B);
memory_conditions_tuple!(A, B, C);
memory_conditions_tuple!(A, B, C, D);
memory_conditions_tuple!(A, B, C, D, E);
memory_conditions_tuple!(A, B, C, D, E, F);
memory_conditions_tuple!(A, B, C, D, E, F, G);

/// A behavior that runs its trigger once per start attempt and stops on its next
/// tick (vanilla `OneShot`).
pub struct OneShot<C, F> {
    conditions: C,
    trigger: F,
    status: BehaviorStatus,
}

impl<E, C, F> BehaviorControl<E> for OneShot<C, F>
where
    E: LivingEntity + ?Sized,
    C: MemoryConditions,
    F: FnMut(&BehaviorContext<'_, E>, C::Accessors) -> bool + Send + Sync,
{
    fn status(&self) -> BehaviorStatus {
        self.status
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        self.conditions.memories()
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let Some(accessors) = self.conditions.bind(ctx.brain()) else {
            return false;
        };
        if !(self.trigger)(ctx, accessors) {
            return false;
        }

        self.status = BehaviorStatus::Running;
        true
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.do_stop(ctx);
    }

    fn do_stop(&mut self, _ctx: &BehaviorContext<'_, E>) {
        self.status = BehaviorStatus::Stopped;
    }
}

/// Builds declarative one-shot behaviors (vanilla `BehaviorBuilder`).
pub struct BehaviorBuilder;

impl BehaviorBuilder {
    /// Vanilla `BehaviorBuilder.create(i -> i.group(conditions...).apply(i, trigger))`.
    pub const fn create<E, C, F>(conditions: C, trigger: F) -> OneShot<C, F>
    where
        E: LivingEntity + ?Sized,
        C: MemoryConditions,
        F: FnMut(&BehaviorContext<'_, E>, C::Accessors) -> bool + Send + Sync,
    {
        OneShot {
            conditions,
            trigger,
            status: BehaviorStatus::Stopped,
        }
    }

    /// Vanilla `BehaviorBuilder.triggerIf(predicate)`: a one-shot that runs while
    /// `predicate` holds for the body.
    pub fn trigger_if<E>(
        predicate: fn(&E) -> bool,
    ) -> OneShot<(), impl FnMut(&BehaviorContext<'_, E>, ()) -> bool + Send + Sync>
    where
        E: LivingEntity + ?Sized,
    {
        Self::create((), move |ctx: &BehaviorContext<'_, E>, ()| {
            predicate(ctx.body)
        })
    }

    /// Vanilla `BehaviorBuilder.triggerIf(predicate, behavior)`: `behavior`, which only
    /// starts while `predicate` holds for the body.
    pub fn trigger_if_then<E, B>(predicate: fn(&E) -> bool, behavior: B) -> TriggerIfThen<E, B>
    where
        E: LivingEntity + ?Sized,
        B: BehaviorControl<E>,
    {
        TriggerIfThen {
            predicate,
            behavior,
        }
    }
}

/// A behavior gated by a body predicate, built by [`BehaviorBuilder::trigger_if_then`].
pub struct TriggerIfThen<E: ?Sized, B> {
    predicate: fn(&E) -> bool,
    behavior: B,
}

impl<E, B> BehaviorControl<E> for TriggerIfThen<E, B>
where
    E: LivingEntity + ?Sized,
    B: BehaviorControl<E>,
{
    fn status(&self) -> BehaviorStatus {
        self.behavior.status()
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        self.behavior.required_memories()
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        (self.predicate)(ctx.body) && self.behavior.try_start(ctx)
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.behavior.tick_or_stop(ctx);
    }

    fn do_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.behavior.do_stop(ctx);
    }
}
