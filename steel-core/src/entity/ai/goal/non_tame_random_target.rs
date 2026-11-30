//! Vanilla `NonTameRandomTargetGoal`.

use super::nearest_attackable_target::NearestAttackableTargetGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::{LivingEntity, PathfinderMob, TamableAnimal};
use crate::world::World;

/// Vanilla `NonTameRandomTargetGoal`: an untamed animal hunts the nearest entity
/// `selector` accepts, checking every ten ticks on average, and keeps after it as long as
/// it still matches.
pub(crate) struct NonTameRandomTargetGoal {
    inner: NearestAttackableTargetGoal,
}

impl NonTameRandomTargetGoal {
    /// Vanilla `super(mob, targetType, 10, mustSee, false, selector)`.
    const RANDOM_INTERVAL: i32 = 10;

    #[must_use]
    pub(crate) fn new(
        must_see: bool,
        selector: impl Fn(&dyn LivingEntity, &World) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: NearestAttackableTargetGoal::new_with_interval(
                Self::RANDOM_INTERVAL,
                must_see,
                false,
                selector,
            ),
        }
    }
}

fn is_tame(mob: &dyn PathfinderMob) -> bool {
    mob.as_tamable_animal().is_some_and(TamableAnimal::is_tame)
}

impl Goal for NonTameRandomTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !is_tame(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.found_target_still_matches(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}
