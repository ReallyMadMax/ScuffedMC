//! Vanilla `SwellGoal`: a creeper close to its target holds still and lets its fuse run.

use super::selector::{Goal, GoalControls};
use crate::entity::entities::CreeperEntity;
use crate::entity::{PathfinderMob, SharedEntity};
use steel_utils::Downcast as _;

/// The goal starts this close to the target (vanilla `distanceToSqr < 9.0`).
const START_DISTANCE_SQR: f64 = 9.0;
/// The fuse backs off once the target is further than this (vanilla `> 49.0`).
const KEEP_DISTANCE_SQR: f64 = 49.0;

/// Vanilla `SwellGoal`.
pub(crate) struct SwellGoal {
    target: Option<SharedEntity>,
}

impl SwellGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self { target: None }
    }

    fn is_alive(target: &SharedEntity) -> bool {
        target
            .as_living_entity()
            .is_some_and(|target| !target.is_dead_or_dying())
    }
}

impl Goal for SwellGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(creeper) = mob.downcast_ref::<CreeperEntity>() else {
            return false;
        };
        creeper.swell_dir() > 0
            || mob.target().is_some_and(|target| {
                Self::is_alive(&target)
                    && mob.position().distance_squared(target.position()) < START_DISTANCE_SQR
            })
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
        self.target = mob.target();
    }

    fn stop(&mut self, _mob: &dyn PathfinderMob) {
        self.target = None;
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(creeper) = mob.downcast_ref::<CreeperEntity>() else {
            return;
        };
        let swell_dir = match self.target.as_ref().filter(|target| Self::is_alive(target)) {
            Some(target)
                if mob.position().distance_squared(target.position()) <= KEEP_DISTANCE_SQR
                    && mob.has_line_of_sight_cached(target.as_ref()) =>
            {
                1
            }
            _ => -1,
        };
        creeper.set_swell_dir(swell_dir);
    }
}
