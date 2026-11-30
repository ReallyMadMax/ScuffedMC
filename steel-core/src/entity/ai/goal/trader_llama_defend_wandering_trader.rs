//! Vanilla `TraderLlama.TraderLlamaDefendWanderingTraderGoal`.

use steel_utils::Downcast as _;

use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::WanderingTraderEntity;
use crate::entity::{PathfinderMob, SharedEntity};

/// A trader llama on a wandering trader's lead takes on whatever last hurt the trader,
/// once for each new hurt.
pub(crate) struct TraderLlamaDefendWanderingTraderGoal {
    target_goal: TargetGoalBase,
    targeting: TargetingConditions,
    owner_last_hurt_by: Option<SharedEntity>,
    timestamp: i32,
}

impl TraderLlamaDefendWanderingTraderGoal {
    /// Vanilla's `TargetGoal(llama, false)`, tested with `TargetingConditions.DEFAULT`.
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(false, false),
            targeting: TargetingConditions::for_combat(),
            owner_last_hurt_by: None,
            timestamp: 0,
        }
    }

    /// The wandering trader holding `mob`'s lead.
    fn leading_trader(mob: &dyn PathfinderMob) -> Option<SharedEntity> {
        mob.as_leashable()?
            .leash_holder()
            .filter(|holder| holder.downcast_ref::<WanderingTraderEntity>().is_some())
    }
}

impl Default for TraderLlamaDefendWanderingTraderGoal {
    fn default() -> Self {
        Self::new()
    }
}

impl Goal for TraderLlamaDefendWanderingTraderGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(owner) = Self::leading_trader(mob) else {
            return false;
        };
        let Some(owner) = owner.as_living_entity() else {
            return false;
        };
        self.owner_last_hurt_by = owner.last_hurt_by_mob();
        let timestamp = owner.last_hurt_by_mob_timestamp();
        let target = self
            .owner_last_hurt_by
            .as_ref()
            .and_then(|hurt_by| hurt_by.as_living_entity());
        timestamp != self.timestamp && self.target_goal.can_attack(mob, target, &self.targeting)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(self.owner_last_hurt_by.as_ref());
        if let Some(owner) = Self::leading_trader(mob)
            && let Some(owner) = owner.as_living_entity()
        {
            self.timestamp = owner.last_hurt_by_mob_timestamp();
        }
        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
    }
}
