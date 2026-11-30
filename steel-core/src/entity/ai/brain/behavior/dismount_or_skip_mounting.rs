use std::sync::Arc;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, registered};
use crate::entity::ai::brain::memory;
use crate::entity::{Entity, LivingEntity, SharedEntity};

/// Gets off, or gives up getting on, a vehicle it should not ride
/// (vanilla `DismountOrSkipMounting`).
pub struct DismountOrSkipMounting;

impl DismountOrSkipMounting {
    /// Rides only living vehicles within `max_walk_dist` that `dont_ride_if` accepts.
    pub fn create<E: LivingEntity>(
        max_walk_dist: i32,
        dont_ride_if: impl Fn(&E, &SharedEntity) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (registered(&memory::RIDE_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (ride_target,)| {
                let body = ctx.body;
                let current = body.vehicle();
                let target = ride_target
                    .try_get()
                    .map(|target| Arc::clone(target.entity()));
                let Some(vehicle) = current.or(target) else {
                    return false;
                };
                if Self::is_vehicle_valid(body, vehicle.as_ref(), max_walk_dist)
                    && !dont_ride_if(body, &vehicle)
                {
                    return false;
                }
                body.stop_riding();
                ride_target.erase(ctx.brain());
                true
            },
        )
    }

    fn is_vehicle_valid(body: &dyn LivingEntity, vehicle: &dyn Entity, max_walk_dist: i32) -> bool {
        let distance = f64::from(max_walk_dist);
        let same_level = match (vehicle.level(), body.level()) {
            (Some(vehicle_level), Some(body_level)) => Arc::ptr_eq(&vehicle_level, &body_level),
            _ => false,
        };
        vehicle.is_alive()
            && vehicle.position().distance_squared(body.position()) < distance * distance
            && same_level
    }
}
