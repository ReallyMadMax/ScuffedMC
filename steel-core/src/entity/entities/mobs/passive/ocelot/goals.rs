//! Vanilla `Ocelot`'s own goals: shying away from players, and fish tempting it only as
//! long as it stays shy.

use steel_utils::Downcast as _;

use super::OcelotEntity;
use crate::entity::ai::goal::{AvoidEntityGoal, Goal, GoalControls, TemptGoal};
use crate::entity::{PathfinderMob, SharedEntity, entity_selector};

/// Vanilla `OcelotAvoidEntityGoal<>(this, Player.class, 16.0F, 0.8, 1.33)`.
const AVOID_PLAYER_DISTANCE: f32 = 16.0;
const AVOID_WALK_SPEED: f64 = 0.8;
const AVOID_SPRINT_SPEED: f64 = 1.33;
/// Vanilla `OcelotTemptGoal(this, 0.6, ...)`: tempted ocelots creep.
const TEMPT_SPEED: f64 = 0.6;

fn ocelot(mob: &dyn PathfinderMob) -> Option<&OcelotEntity> {
    mob.downcast_ref::<OcelotEntity>()
}

fn is_wary(mob: &dyn PathfinderMob) -> bool {
    ocelot(mob).is_some_and(|ocelot| !ocelot.is_trusting())
}

/// Vanilla `Ocelot.OcelotAvoidEntityGoal`: a wary ocelot shies away from players.
pub(super) struct OcelotAvoidEntityGoal {
    inner: AvoidEntityGoal,
}

impl OcelotAvoidEntityGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: AvoidEntityGoal::with_selector(
                AVOID_PLAYER_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _| {
                    target.as_player().is_some()
                        && entity_selector::no_creative_or_spectator(
                            target.as_entity_event_source(),
                        )
                },
            ),
        }
    }
}

impl Goal for OcelotAvoidEntityGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        is_wary(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        is_wary(mob) && self.inner.can_continue_to_use(mob)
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

/// Vanilla `Ocelot.OcelotTemptGoal`: fish tempt an ocelot, which a moving player scares
/// off until it trusts players. Its running state is what taming checks.
pub(super) struct OcelotTemptGoal {
    inner: TemptGoal,
}

impl OcelotTemptGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: TemptGoal::new(TEMPT_SPEED, OcelotEntity::is_ocelot_food, true)
                .with_scare_condition(is_wary),
        }
    }
}

impl Goal for OcelotTemptGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if let Some(ocelot) = ocelot(mob) {
            ocelot.set_tempted(true);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        if let Some(ocelot) = ocelot(mob) {
            ocelot.set_tempted(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}
