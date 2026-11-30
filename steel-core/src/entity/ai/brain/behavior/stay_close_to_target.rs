use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, PositionTracker, registered};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, WalkTarget};

/// Walks back towards a target once it is too far away (vanilla `StayCloseToTarget`).
pub struct StayCloseToTarget;

impl StayCloseToTarget {
    /// While `should_run` holds and the target `target_position_getter` finds is at least
    /// `too_far` blocks away, walks to within `close_enough` blocks of it at
    /// `speed_modifier`.
    pub fn create<E: LivingEntity>(
        target_position_getter: fn(&E) -> Option<PositionTracker>,
        should_run: fn(&E) -> bool,
        close_enough: i32,
        too_far: i32,
        speed_modifier: f32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                registered(&memory::WALK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (look_target, walk_target)| {
                let Some(target) = target_position_getter(ctx.body) else {
                    return false;
                };
                if !should_run(ctx.body) {
                    return false;
                }
                let too_far = f64::from(too_far);
                if ctx
                    .body
                    .position()
                    .distance_squared(target.current_position())
                    < too_far * too_far
                {
                    return false;
                }

                let brain = ctx.brain();
                look_target.set(brain, target.clone());
                walk_target.set(brain, WalkTarget::new(target, speed_modifier, close_enough));
                true
            },
        )
    }
}
