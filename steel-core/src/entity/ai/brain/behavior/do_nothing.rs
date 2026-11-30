use super::{BehaviorContext, BehaviorControl, BehaviorStatus};
use crate::entity::ai::brain::memory::MemoryKey;

/// Idles for a uniformly chosen `min_duration..=max_duration` ticks (vanilla `DoNothing`).
pub struct DoNothing {
    min_duration: i32,
    max_duration: i32,
    status: BehaviorStatus,
    end_timestamp: i64,
}

impl DoNothing {
    #[must_use]
    pub const fn new(min_duration: i32, max_duration: i32) -> Self {
        Self {
            min_duration,
            max_duration,
            status: BehaviorStatus::Stopped,
            end_timestamp: 0,
        }
    }
}

impl<E: ?Sized> BehaviorControl<E> for DoNothing {
    fn status(&self) -> BehaviorStatus {
        self.status
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        Vec::new()
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.status = BehaviorStatus::Running;
        let duration =
            self.min_duration + rand::random_range(0..self.max_duration + 1 - self.min_duration);
        self.end_timestamp = ctx.game_time + i64::from(duration);
        true
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        if ctx.game_time > self.end_timestamp {
            self.do_stop(ctx);
        }
    }

    fn do_stop(&mut self, _ctx: &BehaviorContext<'_, E>) {
        self.status = BehaviorStatus::Stopped;
    }
}
