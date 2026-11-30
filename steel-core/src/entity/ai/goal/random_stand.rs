//! Vanilla `RandomStandGoal`: idle horses rear now and then.

use super::selector::{Goal, GoalControls};
use crate::entity::PathfinderMob;

/// Vanilla `canUse`: past the interval, the chance to rear grows by one in this many
/// each tick.
const STAND_CHANCE_SCALE: i32 = 1000;
/// Vanilla `canUse`: once due, a horse rears one time in this many.
const STAND_ROLL: i32 = 10;

/// Rears a horse at random intervals that start at minus its ambient stand interval
/// and count up each tick.
pub struct RandomStandGoal {
    /// Vanilla `nextStand`, unset until the first check reads the horse's interval
    /// (vanilla reads it in the constructor).
    next_stand: Option<i32>,
}

impl RandomStandGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self { next_stand: None }
    }
}

impl Goal for RandomStandGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(horse) = mob.as_abstract_horse() else {
            return false;
        };
        let next_stand = self
            .next_stand
            .get_or_insert_with(|| -horse.ambient_stand_interval());
        *next_stand += 1;
        if *next_stand <= 0 || rand::random_range(0..STAND_CHANCE_SCALE) >= *next_stand {
            return false;
        }
        self.next_stand = Some(-horse.ambient_stand_interval());
        !mob.is_immobile() && rand::random_range(0..STAND_ROLL) == 0
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(horse) = mob.as_abstract_horse() else {
            return;
        };
        horse.stand_if_possible();
        if let Some(sound) = horse.ambient_stand_sound() {
            mob.play_sound(sound, 1.0, 1.0);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }
}
