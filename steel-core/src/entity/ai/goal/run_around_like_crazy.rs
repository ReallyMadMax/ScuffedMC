//! Vanilla `RunAroundLikeCrazyGoal`: an untamed horse bolts under its rider until it
//! either accepts them or bucks them off.

use glam::DVec3;
use steel_utils::entity_events::EntityStatus;

use super::random_pos::default_random_pos;
use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `DefaultRandomPos.getPos(horse, 5, 4)`: how far the horse bolts sideways.
const BOLT_HORIZONTAL_DISTANCE: i32 = 5;
/// Vanilla `DefaultRandomPos.getPos(horse, 5, 4)`: how far the horse bolts up or down.
const BOLT_VERTICAL_DISTANCE: i32 = 4;
/// Vanilla `tick`: one tick in this many (before the tick delay adjustment) the horse
/// decides on its rider.
const DECIDE_CHANCE_TICKS: i32 = 50;
/// Vanilla `tick`: temper a bucked-off player leaves behind.
const BUCK_TEMPER_GAIN: i32 = 5;

/// Runs an untamed, ridden horse to random spots; now and then it tames to a player
/// rider with a chance of its temper over its maximum, or gains temper and throws them.
pub struct RunAroundLikeCrazyGoal {
    speed_modifier: f64,
    target: DVec3,
}

impl RunAroundLikeCrazyGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            target: DVec3::ZERO,
        }
    }
}

impl Goal for RunAroundLikeCrazyGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(horse) = mob.as_abstract_horse() else {
            return false;
        };
        if horse.is_mob_controlled() || horse.is_tamed() || !mob.is_vehicle() {
            return false;
        }
        let Some(target) =
            default_random_pos(mob, BOLT_HORIZONTAL_DISTANCE, BOLT_VERTICAL_DISTANCE)
        else {
            return false;
        };
        self.target = target;
        true
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.move_to_pos(self.target, self.speed_modifier);
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.as_abstract_horse()
            .is_some_and(|horse| !horse.is_tamed())
            && !mob.mob_base().navigation().lock().is_done()
            && mob.is_vehicle()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(horse) = mob.as_abstract_horse() else {
            return;
        };
        if horse.is_tamed() || rand::random_range(0..reduced_tick_delay(DECIDE_CHANCE_TICKS)) != 0 {
            return;
        }
        let Some(passenger) = mob.first_passenger() else {
            return;
        };
        if let Some(player) = passenger.as_player() {
            let temper = horse.temper();
            let max_temper = horse.max_temper();
            if max_temper > 0 && rand::random_range(0..max_temper) < temper {
                horse.tame_with_name(player);
                return;
            }
            horse.modify_temper(BUCK_TEMPER_GAIN);
        }
        mob.eject_passengers();
        horse.make_mad();
        mob.broadcast_entity_event(EntityStatus::TamingFailed);
    }
}
