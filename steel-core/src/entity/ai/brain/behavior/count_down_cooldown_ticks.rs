use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{MemoryModuleType, MemoryStatus};

/// Counts a cooldown memory down to zero, then erases it (vanilla `CountDownCooldownTicks`).
pub struct CountDownCooldownTicks {
    cooldown_ticks: &'static MemoryModuleType<i32>,
}

impl CountDownCooldownTicks {
    /// Counts `cooldown_ticks` down by one every brain tick.
    #[must_use]
    pub fn new(cooldown_ticks: &'static MemoryModuleType<i32>) -> Behavior<Self> {
        Behavior::new(
            vec![(cooldown_ticks.key(), MemoryStatus::ValuePresent)],
            Self { cooldown_ticks },
        )
    }
}

impl<E: LivingEntity> BehaviorHooks<E> for CountDownCooldownTicks {
    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain()
            .get_memory(self.cooldown_ticks)
            .is_some_and(|ticks| ticks > 0)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        if let Some(ticks) = brain.get_memory(self.cooldown_ticks) {
            brain.set_memory(self.cooldown_ticks, ticks - 1);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.brain().erase_memory(self.cooldown_ticks);
    }
}
