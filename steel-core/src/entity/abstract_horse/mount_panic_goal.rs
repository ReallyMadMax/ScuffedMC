//! Vanilla `AbstractHorse.MountPanicGoal`.

use crate::entity::ai::goal::{Goal, GoalControls, PanicGoal};
use crate::entity::{PathfinderMob, SharedEntity};

/// A [`PanicGoal`] that never starts while a mob rides and steers the horse.
pub struct MountPanicGoal {
    panic: PanicGoal,
}

impl MountPanicGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            panic: PanicGoal::new(speed_modifier),
        }
    }
}

impl Goal for MountPanicGoal {
    fn controls(&self) -> GoalControls {
        self.panic.controls()
    }

    fn is_panic_goal(&self) -> bool {
        true
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.as_abstract_horse()
            .is_none_or(|horse| !horse.is_mob_controlled())
            && self.panic.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.panic.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.panic.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.panic.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.panic.tick(mob, entity);
    }
}
