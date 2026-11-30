use steel_registry::entity_data::EntityPose;

use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Ticks a croak lasts.
const CROAK_TICKS: i32 = 60;
const TIME_OUT_DURATION: i32 = 100;

/// Croaks in place while standing still out of liquid (vanilla `Croak`).
pub struct Croak {
    croak_counter: i32,
}

impl Croak {
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::with_duration(
            vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
            TIME_OUT_DURATION,
            Self { croak_counter: 0 },
        )
    }
}

impl<E: LivingEntity> BehaviorHooks<E> for Croak {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.body.pose() == EntityPose::Standing
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, E>) -> bool {
        self.croak_counter < CROAK_TICKS
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        if !ctx.body.is_in_liquid() {
            ctx.body.set_pose(EntityPose::Croaking);
            self.croak_counter = 0;
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.body.set_pose(EntityPose::Standing);
    }

    fn tick(&mut self, _ctx: &BehaviorContext<'_, E>) {
        self.croak_counter += 1;
    }
}
