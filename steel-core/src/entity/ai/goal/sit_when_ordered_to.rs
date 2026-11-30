//! Vanilla `SitWhenOrderedToGoal`.

use std::sync::Arc;

use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, TELEPORT_WHEN_DISTANCE_IS_SQ, TamableAnimal};

/// Vanilla `SitWhenOrderedToGoal`: a tamed animal told to sit stays seated, unless it is
/// swimming, falling, or its nearby owner is under attack.
pub struct SitWhenOrderedToGoal;

impl SitWhenOrderedToGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self
    }
}

fn tamable(mob: &dyn PathfinderMob) -> Option<&dyn TamableAnimal> {
    mob.as_tamable_animal()
}

impl Goal for SitWhenOrderedToGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(tamable) = tamable(mob) else {
            return false;
        };
        let ordered_to_sit = tamable.is_ordered_to_sit();
        if !ordered_to_sit && !tamable.is_tame() {
            return false;
        }
        if mob.is_in_water() || !mob.on_ground() {
            return false;
        }
        let Some(owner) = tamable.owner() else {
            return true;
        };
        let same_level = match (owner.level(), mob.level()) {
            (Some(owner_level), Some(level)) => Arc::ptr_eq(&owner_level, &level),
            _ => false,
        };
        if !same_level {
            return true;
        }
        let owner_under_attack = mob.position().distance_squared(owner.position())
            < TELEPORT_WHEN_DISTANCE_IS_SQ
            && owner
                .as_living_entity()
                .is_some_and(|owner| owner.last_hurt_by_mob().is_some());
        !owner_under_attack && ordered_to_sit
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        tamable(mob).is_some_and(TamableAnimal::is_ordered_to_sit)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
        if let Some(tamable) = tamable(mob) {
            tamable.set_in_sitting_pose(true);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(tamable) = tamable(mob) {
            tamable.set_in_sitting_pose(false);
        }
    }
}
