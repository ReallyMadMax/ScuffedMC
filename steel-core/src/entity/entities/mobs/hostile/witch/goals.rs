//! The witch's raid target goals: vanilla `NearestHealableRaiderTargetGoal` and
//! `NearestAttackableWitchTargetGoal`, which share the healing cooldown.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::entity::ai::goal::{
    Goal, GoalControls, NearestAttackableTargetGoal, reduced_tick_delay,
};
use crate::entity::{PathfinderMob, Raider, SharedEntity};

/// Vanilla `NearestHealableRaiderTargetGoal.start`: `reducedTickDelay(200)`.
const HEAL_COOLDOWN: i32 = 200;

/// Vanilla `NearestHealableRaiderTargetGoal`: in a raid, now and then the witch picks a
/// fellow raider to heal.
pub(crate) struct NearestHealableRaiderTargetGoal {
    inner: NearestAttackableTargetGoal,
    cooldown: Arc<AtomicI32>,
}

impl NearestHealableRaiderTargetGoal {
    pub(crate) const fn new(inner: NearestAttackableTargetGoal, cooldown: Arc<AtomicI32>) -> Self {
        Self { inner, cooldown }
    }
}

impl Goal for NearestHealableRaiderTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.cooldown.load(Ordering::Relaxed) > 0 || !rand::random::<bool>() {
            return false;
        }
        if !mob.as_raider().is_some_and(Raider::has_active_raid) {
            return false;
        }
        self.inner.find_target(mob);
        self.inner.target().is_some()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.cooldown
            .store(reduced_tick_delay(HEAL_COOLDOWN), Ordering::Relaxed);
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `NearestAttackableWitchTargetGoal`: the player target goal, paused while the
/// witch's healing cooldown runs.
pub(crate) struct NearestAttackableWitchTargetGoal {
    inner: NearestAttackableTargetGoal,
    can_attack: Arc<AtomicBool>,
}

impl NearestAttackableWitchTargetGoal {
    pub(crate) const fn new(
        inner: NearestAttackableTargetGoal,
        can_attack: Arc<AtomicBool>,
    ) -> Self {
        Self { inner, can_attack }
    }
}

impl Goal for NearestAttackableWitchTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.can_attack.load(Ordering::Relaxed) && self.inner.can_use(mob)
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
        self.inner.tick(mob, entity);
    }
}
