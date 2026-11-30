use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, WalkTarget};

/// Walks towards whatever the body is looking at (vanilla `SetWalkTargetFromLookTarget`).
pub struct SetWalkTargetFromLookTarget;

impl SetWalkTargetFromLookTarget {
    /// Walks to `LOOK_TARGET` at `speed_modifier` until within `close_enough_distance` blocks.
    pub fn create<E: LivingEntity>(
        speed_modifier: f32,
        close_enough_distance: i32,
    ) -> impl BehaviorControl<E> {
        Self::create_if(|_| true, move |_| speed_modifier, close_enough_distance)
    }

    /// Walks to `LOOK_TARGET` while `can_set_walk_target` holds, at the speed
    /// `speed_modifier` gives, until within `close_enough_distance` blocks.
    pub fn create_if<E: LivingEntity>(
        can_set_walk_target: impl Fn(&E) -> bool + Send + Sync,
        speed_modifier: impl Fn(&E) -> f32 + Send + Sync,
        close_enough_distance: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET), present(&memory::LOOK_TARGET)),
            move |ctx: &BehaviorContext<'_, E>, (walk_target, look_target)| {
                if !can_set_walk_target(ctx.body) {
                    return false;
                }
                walk_target.set(
                    ctx.brain(),
                    WalkTarget::new(
                        look_target.into_value(),
                        speed_modifier(ctx.body),
                        close_enough_distance,
                    ),
                );
                true
            },
        )
    }
}
