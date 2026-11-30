//! Vanilla `FollowOwnerGoal`.

use glam::DVec3;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::ai::path::PathType;
use crate::entity::{PathfinderMob, SharedEntity, TamableAnimal, runtime_random};

/// Vanilla `FollowOwnerGoal`: the path is recomputed every this many ticks.
const RECALCULATE_PATH_TICKS: i32 = 10;
/// Vanilla `setLookAt(owner, 10.0F, ...)`.
const LOOK_Y_MAX_ROT_SPEED: f32 = 10.0;

/// Vanilla `FollowOwnerGoal`: a tamed animal more than `start_distance` from its owner
/// walks over until within `stop_distance`, and teleports once out of reach.
pub struct FollowOwnerGoal {
    owner: Option<SharedEntity>,
    speed_modifier: f64,
    time_to_recalc_path: i32,
    stop_distance: f32,
    start_distance: f32,
    old_water_cost: f32,
}

impl FollowOwnerGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64, start_distance: f32, stop_distance: f32) -> Self {
        Self {
            owner: None,
            speed_modifier,
            time_to_recalc_path: 0,
            stop_distance,
            start_distance,
            old_water_cost: 0.0,
        }
    }
}

fn tamable(mob: &dyn PathfinderMob) -> Option<&dyn TamableAnimal> {
    mob.as_tamable_animal()
}

impl Goal for FollowOwnerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(tamable) = tamable(mob) else {
            return false;
        };
        let Some(owner) = tamable.owner() else {
            return false;
        };
        if tamable.unable_to_move_to_owner() {
            return false;
        }
        let start_distance = f64::from(self.start_distance * self.start_distance);
        if mob.position().distance_squared(owner.position()) < start_distance {
            return false;
        }
        self.owner = Some(owner);
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if mob.mob_base().navigation().lock().is_done() {
            return false;
        }
        let (Some(tamable), Some(owner)) = (tamable(mob), &self.owner) else {
            return false;
        };
        let stop_distance = f64::from(self.stop_distance * self.stop_distance);
        !tamable.unable_to_move_to_owner()
            && mob.position().distance_squared(owner.position()) > stop_distance
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.time_to_recalc_path = 0;
        self.old_water_cost = mob.get_pathfinding_malus(PathType::Water);
        mob.set_pathfinding_malus(PathType::Water, 0.0);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.owner = None;
        mob.mob_base().navigation().lock().stop();
        mob.set_pathfinding_malus(PathType::Water, self.old_water_cost);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(tamable), Some(owner)) = (tamable(mob), &self.owner) else {
            return;
        };
        let owner_far_away = tamable.should_try_teleport_to_owner();
        if !owner_far_away {
            let position = owner.position();
            mob.mob_base().controls().lock().look_control.set_look_at(
                DVec3::new(position.x, owner.get_eye_y(), position.z),
                LOOK_Y_MAX_ROT_SPEED,
                mob.max_head_x_rot(),
            );
        }

        self.time_to_recalc_path -= 1;
        if self.time_to_recalc_path > 0 {
            return;
        }
        self.time_to_recalc_path = reduced_tick_delay(RECALCULATE_PATH_TICKS);
        if owner_far_away {
            tamable.try_to_teleport_to_owner(&mut runtime_random());
        } else {
            mob.move_to_pos(owner.position(), self.speed_modifier);
        }
    }
}
