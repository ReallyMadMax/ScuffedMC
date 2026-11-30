//! Vanilla `OwnerHurtByTargetGoal`.

use steel_registry::vanilla_damage_type_tags::DamageTypeTag;

use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{LivingEntity, OwnableEntity, PathfinderMob, SharedEntity};

/// Vanilla `getLastDamageSource(100)`: the owner's injury counts for this many ticks.
const OWNER_DAMAGE_SOURCE_TIMEOUT_TICKS: i64 = 100;

/// Vanilla `OwnerHurtByTargetGoal`: a tamed animal turns on whoever hurt its owner.
pub struct OwnerHurtByTargetGoal {
    target_goal: TargetGoalBase,
    owner_last_hurt_by: Option<SharedEntity>,
    timestamp: i32,
}

impl OwnerHurtByTargetGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(false, false),
            owner_last_hurt_by: None,
            timestamp: 0,
        }
    }
}

impl Goal for OwnerHurtByTargetGoal {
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
        if owner
            .last_damage_source_within(OWNER_DAMAGE_SOURCE_TIMEOUT_TICKS)
            .is_none_or(|source| source.is(&DamageTypeTag::NO_WOLF_RETALIATION))
        {
            return false;
        }
        self.owner_last_hurt_by = owner.last_hurt_by_mob();
        let attacker = self
            .owner_last_hurt_by
            .as_ref()
            .and_then(|attacker| attacker.as_living_entity());
        owner.last_hurt_by_mob_timestamp() != self.timestamp
            && self
                .target_goal
                .can_attack(mob, attacker, &TargetingConditions::for_combat())
            && attacker.is_some_and(|attacker| tamable.wants_to_attack(attacker, owner))
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(self.owner_last_hurt_by.as_ref());
        if let Some(timestamp) = mob
            .as_tamable_animal()
            .and_then(OwnableEntity::owner)
            .as_ref()
            .and_then(|owner| {
                owner
                    .as_living_entity()
                    .map(LivingEntity::last_hurt_by_mob_timestamp)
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
