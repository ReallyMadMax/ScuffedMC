//! The wolf's own goals.

use steel_utils::Downcast as _;

use crate::entity::ai::goal::{AvoidEntityGoal, Goal, GoalControls};
use crate::entity::entities::WolfEntity;
use crate::entity::{PathfinderMob, SharedEntity, TamableAnimal as _, entity_selector};

/// Vanilla `registerGoals`: how far a wild wolf notices a llama.
const AVOID_LLAMA_DISTANCE: f32 = 24.0;
/// Vanilla `registerGoals`: the wolf's speed fleeing a llama, near it and farther off.
const AVOID_LLAMA_SPEED: f64 = 1.5;
/// Vanilla `avoidLlama`: the bound of the roll a llama's strength must reach.
const LLAMA_STRENGTH_ROLL_BOUND: i32 = 5;

/// Vanilla `Wolf.WolfAvoidEntityGoal`: a wild wolf flees a llama strong enough to scare
/// it, and drops its target while it does.
pub(crate) struct WolfAvoidEntityGoal {
    inner: AvoidEntityGoal,
}

impl WolfAvoidEntityGoal {
    /// Vanilla's `WolfAvoidEntityGoal<>(this, Llama.class, 24.0F, 1.5, 1.5)`.
    #[must_use]
    pub(crate) fn llamas() -> Self {
        Self {
            inner: AvoidEntityGoal::with_selector(
                AVOID_LLAMA_DISTANCE,
                AVOID_LLAMA_SPEED,
                AVOID_LLAMA_SPEED,
                |target, _| {
                    target.as_llama().is_some()
                        && entity_selector::no_creative_or_spectator(
                            target.as_entity_event_source(),
                        )
                },
            ),
        }
    }
}

impl Goal for WolfAvoidEntityGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    /// Vanilla `canUse`: an untamed wolf found a llama to flee whose strength reaches a
    /// roll below five.
    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !self.inner.can_use(mob) {
            return false;
        }
        let Some(llama) = self
            .inner
            .to_avoid()
            .and_then(|to_avoid| to_avoid.as_llama())
        else {
            return false;
        };
        mob.downcast_ref::<WolfEntity>()
            .is_some_and(|wolf| !wolf.is_tame())
            && llama.strength() >= rand::random_range(0..LLAMA_STRENGTH_ROLL_BOUND)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(None);
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let _ = mob.set_target(None);
        self.inner.tick(mob, entity);
    }
}
