use std::sync::Arc;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker};
use super::{absent, present, registered};
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::{LivingEntity, start_riding_entities};

/// Vanilla `CLOSE_ENOUGH_TO_START_RIDING_DIST`.
const CLOSE_ENOUGH_TO_START_RIDING_DIST: f64 = 1.0;
const WALK_CLOSE_ENOUGH: i32 = 1;

/// Walks to its ride target and climbs on (vanilla `Mount`).
pub struct Mount;

impl Mount {
    /// Walks at `speed_modifier`.
    pub fn create<E: LivingEntity>(speed_modifier: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                absent(&memory::WALK_TARGET),
                present(&memory::RIDE_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (look_target, walk_target, ride_target)| {
                let body = ctx.body;
                if body.is_passenger() {
                    return false;
                }
                let vehicle = ride_target.get().entity();
                let close = vehicle.position().distance_squared(body.position())
                    < CLOSE_ENOUGH_TO_START_RIDING_DIST * CLOSE_ENOUGH_TO_START_RIDING_DIST;
                if close {
                    let _ = start_riding_entities(ctx.entity, vehicle);
                } else {
                    let brain = ctx.brain();
                    look_target.set(brain, EntityTracker::new(Arc::clone(vehicle), true).into());
                    walk_target.set(
                        brain,
                        WalkTarget::new(
                            EntityTracker::new(Arc::clone(vehicle), false).into(),
                            speed_modifier,
                            WALK_CLOSE_ENOUGH,
                        ),
                    );
                }
                true
            },
        )
    }
}
