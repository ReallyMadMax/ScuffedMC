//! The spider's own goals: it hunts only in the dark, and may lose interest in light.

use crate::entity::ai::goal::{Goal, GoalControls, MeleeAttackGoal, NearestAttackableTargetGoal};
use crate::entity::{PathfinderMob, SharedEntity};

/// At this light-dependent value or brighter, a spider stays calm.
const CALM_LIGHT: f32 = 0.5;
/// In light, a hunting spider gives up with a 1 in this many chance each check.
const GIVE_UP_ROLL: u32 = 100;

fn in_light(mob: &dyn PathfinderMob) -> bool {
    mob.get_light_level_dependent_magic_value() >= CALM_LIGHT
}

/// Vanilla `Spider.SpiderAttackGoal`: melee that keeps after an unseen target, never
/// while carrying a rider, and that light may end.
pub(super) struct SpiderAttackGoal {
    melee: MeleeAttackGoal,
}

impl SpiderAttackGoal {
    pub(super) const fn new() -> Self {
        Self {
            melee: MeleeAttackGoal::new(1.0, true),
        }
    }
}

impl Goal for SpiderAttackGoal {
    fn controls(&self) -> GoalControls {
        self.melee.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.melee.can_use(mob) && !mob.is_vehicle()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if in_light(mob) && rand::random_range(0..GIVE_UP_ROLL) == 0 {
            let _ = mob.set_target(None);
            return false;
        }
        self.melee.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.melee.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.melee.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.melee.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.melee.tick(mob, entity);
    }
}

/// Vanilla `Spider.SpiderTargetGoal`: picks targets only in the dark.
pub(super) struct SpiderTargetGoal {
    inner: NearestAttackableTargetGoal,
}

impl SpiderTargetGoal {
    pub(super) const fn new(inner: NearestAttackableTargetGoal) -> Self {
        Self { inner }
    }
}

impl Goal for SpiderTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !in_light(mob) && self.inner.can_use(mob)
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

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}
