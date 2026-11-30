//! Vanilla `TamableAnimal.TamableAnimalPanicGoal`.

use super::panic_goal::{PanicCauses, PanicGoal};
use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity, runtime_random};

/// Vanilla `TamableAnimal.TamableAnimalPanicGoal`: a panicking tamed animal that lost its
/// owner from sight teleports back to it.
pub struct TamableAnimalPanicGoal {
    inner: PanicGoal,
}

impl TamableAnimalPanicGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: PanicGoal::new(speed_modifier),
        }
    }

    /// Panics at the damage `panic_causes` names, as vanilla's two-argument constructor.
    #[must_use]
    pub(crate) const fn with_panic_causes(speed_modifier: f64, panic_causes: PanicCauses) -> Self {
        Self {
            inner: PanicGoal::with_panic_causes(speed_modifier, panic_causes),
        }
    }
}

impl Goal for TamableAnimalPanicGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn is_panic_goal(&self) -> bool {
        self.inner.is_panic_goal()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        if let Some(tamable) = mob.as_tamable_animal()
            && !tamable.unable_to_move_to_owner()
            && tamable.should_try_teleport_to_owner()
        {
            tamable.try_to_teleport_to_owner(&mut runtime_random());
        }
        self.inner.tick(mob, entity);
    }
}
