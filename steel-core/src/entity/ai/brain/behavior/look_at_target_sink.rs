use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Turns the head towards `LOOK_TARGET` while it stays visible (vanilla `LookAtTargetSink`).
pub struct LookAtTargetSink;

impl LookAtTargetSink {
    /// Looks for a uniformly chosen `min_duration..=max_duration` ticks at most.
    #[must_use]
    pub fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![(memory::LOOK_TARGET.key(), MemoryStatus::ValuePresent)],
            min_duration,
            max_duration,
            Self,
        )
    }
}

impl<E: Mob> BehaviorHooks<E> for LookAtTargetSink {
    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain()
            .get_memory(&memory::LOOK_TARGET)
            .is_some_and(|target| target.is_visible_by(ctx.body))
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.brain().erase_memory(&memory::LOOK_TARGET);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(target) = ctx.brain().get_memory(&memory::LOOK_TARGET) else {
            return;
        };
        ctx.body
            .mob_base()
            .controls()
            .lock()
            .look_control
            .set_look_at(
                target.current_position(),
                ctx.body.head_rot_speed(),
                ctx.body.max_head_x_rot(),
            );
    }
}
