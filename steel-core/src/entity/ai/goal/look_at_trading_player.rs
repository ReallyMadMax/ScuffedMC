//! Vanilla `LookAtTradingPlayerGoal`: a merchant watches the player it trades with.

use super::look_at_player::LookAtPlayerGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};
use crate::trading::Merchant;

/// Vanilla `LookAtTradingPlayerGoal`'s `LookAtPlayerGoal` range.
const LOOK_DISTANCE: f64 = 8.0;

pub struct LookAtTradingPlayerGoal {
    look_at: LookAtPlayerGoal,
}

impl LookAtTradingPlayerGoal {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            look_at: LookAtPlayerGoal::new(LOOK_DISTANCE),
        }
    }
}

impl Goal for LookAtTradingPlayerGoal {
    fn controls(&self) -> GoalControls {
        self.look_at.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(player) = mob.as_merchant().and_then(Merchant::trading_player) else {
            return false;
        };
        self.look_at.set_look_at(Some(player));
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.look_at.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.look_at.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.look_at.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.look_at.tick(mob, entity);
    }
}
