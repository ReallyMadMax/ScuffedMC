//! Vanilla `WanderingTrader.WanderToPositionGoal`: the trader heads for the point the
//! spawner gave it, ten blocks at a time.

use glam::DVec3;
use steel_utils::{BlockPos, Downcast as _};

use super::WanderingTraderEntity;
use crate::entity::ai::goal::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `tick`: a target farther than this is approached in hops of the same length.
const HOP_DISTANCE: f64 = 10.0;

pub(super) struct WanderToPositionGoal {
    stop_distance: f64,
    speed_modifier: f64,
}

impl WanderToPositionGoal {
    pub(super) const fn new(stop_distance: f64, speed_modifier: f64) -> Self {
        Self {
            stop_distance,
            speed_modifier,
        }
    }

    fn wander_target(mob: &dyn PathfinderMob) -> Option<BlockPos> {
        mob.downcast_ref::<WanderingTraderEntity>()
            .and_then(WanderingTraderEntity::wander_target)
    }

    /// Vanilla `isTooFarAway`: `pos.closerToCenterThan` negated.
    fn is_too_far_away(mob: &dyn PathfinderMob, pos: BlockPos, distance: f64) -> bool {
        !pos.closer_to_center_than(mob.position(), distance)
    }
}

impl Goal for WanderToPositionGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::wander_target(mob)
            .is_some_and(|pos| Self::is_too_far_away(mob, pos, self.stop_distance))
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(trader) = mob.downcast_ref::<WanderingTraderEntity>() {
            trader.set_wander_target(None);
        }
        mob.mob_base().navigation().lock().stop();
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(wander_position) = Self::wander_target(mob) else {
            return;
        };
        if !mob.mob_base().navigation().lock().is_done() {
            return;
        }
        let position = mob.position();
        let target = if Self::is_too_far_away(mob, wander_position, HOP_DISTANCE) {
            let direction = DVec3::new(
                f64::from(wander_position.x()) - position.x,
                f64::from(wander_position.y()) - position.y,
                f64::from(wander_position.z()) - position.z,
            )
            .normalize();
            direction * HOP_DISTANCE + position
        } else {
            DVec3::new(
                f64::from(wander_position.x()),
                f64::from(wander_position.y()),
                f64::from(wander_position.z()),
            )
        };
        mob.move_to_pos(target, self.speed_modifier);
    }
}
