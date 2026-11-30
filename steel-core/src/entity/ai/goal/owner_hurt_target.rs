//! Vanilla `OwnerHurtTargetGoal`.

use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{LivingEntity, OwnableEntity, PathfinderMob, SharedEntity};

/// Vanilla `OwnerHurtTargetGoal`: a tamed animal joins in on whatever its owner attacks.
pub struct OwnerHurtTargetGoal {
    target_goal: TargetGoalBase,
    owner_last_hurt: Option<SharedEntity>,
    timestamp: i32,
}

impl OwnerHurtTargetGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(false, false),
            owner_last_hurt: None,
            timestamp: 0,
        }
    }
}

impl Goal for OwnerHurtTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(tamable) = mob.as_tamable_animal() else {
            return false;
        };
        if !tamable.is_tame() || tamable.is_ordered_to_sit() {
            return false;
        }
        let Some(owner) = tamable.owner() else {
            return false;
        };
        let Some(owner) = owner.as_living_entity() else {
            return false;
        };
        self.owner_last_hurt = owner.last_hurt_mob();
        let target = self
            .owner_last_hurt
            .as_ref()
            .and_then(|target| target.as_living_entity());
        owner.last_hurt_mob_timestamp() != self.timestamp
            && self
                .target_goal
                .can_attack(mob, target, &TargetingConditions::for_combat())
            && target.is_some_and(|target| tamable.wants_to_attack(target, owner))
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(self.owner_last_hurt.as_ref());
        if let Some(timestamp) = mob
            .as_tamable_animal()
            .and_then(OwnableEntity::owner)
            .as_ref()
            .and_then(|owner| {
                owner
                    .as_living_entity()
                    .map(LivingEntity::last_hurt_mob_timestamp)
            })
        {
            self.timestamp = timestamp;
        }
        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
    }
}
