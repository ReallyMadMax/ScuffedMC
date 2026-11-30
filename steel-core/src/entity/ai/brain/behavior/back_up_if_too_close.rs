use std::sync::Arc;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker};
use super::{absent, present, registered};
use crate::entity::Mob;
use crate::entity::ai::brain::memory;
use crate::entity::ai::control::rotate_if_necessary;

/// Backs away from a target that is too close (vanilla `BackUpIfTooClose`).
pub struct BackUpIfTooClose;

impl BackUpIfTooClose {
    /// Strafes back at `strafe_speed` from a visible target within `too_close_distance`.
    pub fn create<E: Mob>(too_close_distance: i32, strafe_speed: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                absent(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
                present(&memory::ATTACK_TARGET),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>, (_, look_target, attack_target, visible)| {
                let body = ctx.body;
                let target = attack_target.get();
                let distance = f64::from(too_close_distance);
                if target.entity().position().distance_squared(body.position())
                    >= distance * distance
                    || !visible.get().contains(body, &**target.entity())
                {
                    return false;
                }
                look_target.set(
                    ctx.brain(),
                    EntityTracker::new(Arc::clone(target.entity()), true).into(),
                );
                body.mob_base()
                    .controls()
                    .lock()
                    .move_control
                    .strafe(-strafe_speed, 0.0);
                let (yaw, pitch) = body.rotation();
                body.set_rotation((rotate_if_necessary(yaw, body.y_head_rot(), 0.0), pitch));
                true
            },
        )
    }
}
