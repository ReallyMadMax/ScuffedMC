//! Vanilla `WitherBoss.WitherDoNothingGoal`.

use steel_utils::Downcast as _;

use super::WitherBossEntity;
use crate::entity::PathfinderMob;
use crate::entity::ai::goal::{Goal, GoalControls};

/// Vanilla `WitherDoNothingGoal`: holds the wither still while it charges up.
pub(crate) struct WitherDoNothingGoal;

impl Goal for WitherDoNothingGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::JUMP | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.downcast_ref::<WitherBossEntity>()
            .is_some_and(|wither| wither.invulnerable_ticks() > 0)
    }
}
