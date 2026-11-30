//! Vanilla `WaterAvoidingRandomFlyingGoal`.

use glam::DVec3;

use super::random_pos::{QUARTER_TURN_F32_RADIANS, air_and_water_random_pos, hover_random_pos};
use super::random_stroll::RandomStrollGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::PathfinderMob;

/// Vanilla `getPosition`: a flier wanders up to this far sideways...
const WANDER_HORIZONTAL: i32 = 8;
/// ...hovering up to this far up or down...
const HOVER_VERTICAL: i32 = 7;
/// ...between this and this high above the ground...
const HOVER_MAX_HEIGHT: i32 = 3;
const HOVER_MIN_HEIGHT: i32 = 1;
/// ...or, with no ground near, up to this far up or down, this far above the ground.
const AIR_VERTICAL: i32 = 4;
const AIR_FLYING_HEIGHT: i32 = -2;

/// Vanilla `WaterAvoidingRandomFlyingGoal`: an idle flier wanders roughly the way it looks,
/// hovering above the ground.
pub struct WaterAvoidingRandomFlyingGoal {
    stroll: RandomStrollGoal,
}

impl WaterAvoidingRandomFlyingGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            stroll: RandomStrollGoal::new(speed_modifier),
        }
    }

    /// The vanilla `getPosition`, for subclasses that fall back to it.
    pub(crate) fn flying_position(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let wander_direction = mob.old_view_vector();
        hover_random_pos(
            mob,
            WANDER_HORIZONTAL,
            HOVER_VERTICAL,
            wander_direction.x,
            wander_direction.z,
            QUARTER_TURN_F32_RADIANS,
            HOVER_MAX_HEIGHT,
            HOVER_MIN_HEIGHT,
        )
        .or_else(|| {
            air_and_water_random_pos(
                mob,
                WANDER_HORIZONTAL,
                AIR_VERTICAL,
                AIR_FLYING_HEIGHT,
                wander_direction.x,
                wander_direction.z,
                QUARTER_TURN_F32_RADIANS,
            )
        })
    }

    /// [`Goal::can_use`] picking the destination with `position`, for vanilla subclasses
    /// that override `getPosition`.
    pub(crate) fn can_use_with_position(
        &mut self,
        mob: &dyn PathfinderMob,
        position: impl FnMut(&dyn PathfinderMob) -> Option<DVec3>,
    ) -> bool {
        self.stroll.can_use_with_position(mob, position)
    }
}

impl Goal for WaterAvoidingRandomFlyingGoal {
    fn controls(&self) -> GoalControls {
        self.stroll.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.stroll
            .can_use_with_position(mob, Self::flying_position)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.stroll.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.stroll.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.stroll.stop(mob);
    }
}
