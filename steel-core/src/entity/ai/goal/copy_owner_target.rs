//! Vanilla `Vex.VexCopyOwnerTargetGoal`: a summoned mob takes on its owner's target.

use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `VexCopyOwnerTargetGoal`.
pub(crate) struct CopyOwnerTargetGoal {
    target_goal: TargetGoalBase,
}

impl CopyOwnerTargetGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(false, false),
        }
    }

    /// The owner's target, when the owner is a loaded mob.
    fn owner_target(mob: &dyn PathfinderMob) -> Option<SharedEntity> {
        let owner = mob.as_ownable_entity()?.owner()?;
        owner.as_mob()?.target()
    }
}

impl Goal for CopyOwnerTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(target) = Self::owner_target(mob) else {
            return false;
        };
        let copy_owner_targeting = TargetingConditions::for_non_combat()
            .ignore_line_of_sight()
            .ignore_invisibility_testing();
        self.target_goal
            .can_attack(mob, target.as_living_entity(), &copy_owner_targeting)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let target = Self::owner_target(mob);
        let _ = mob.set_target(target.as_ref());
        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
    }
}
