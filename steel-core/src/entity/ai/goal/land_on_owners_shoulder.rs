//! Vanilla `LandOnOwnersShoulderGoal`.

use super::selector::{Goal, GoalControls};
use crate::entity::{Entity as _, PathfinderMob, SharedEntity};

/// Vanilla `LandOnOwnersShoulderGoal`: a tamed shoulder rider flies onto its owner's
/// shoulder once it bumps into them.
pub struct LandOnOwnersShoulderGoal {
    is_sitting_on_shoulder: bool,
}

impl LandOnOwnersShoulderGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            is_sitting_on_shoulder: false,
        }
    }
}

impl Goal for LandOnOwnersShoulderGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(rider) = mob.as_shoulder_riding_entity() else {
            return false;
        };
        let Some(owner) = rider.owner() else {
            return false;
        };
        let Some(owner) = owner.as_player() else {
            return false;
        };
        let owner_that_can_be_sat_on = !owner.is_spectator()
            && !owner.is_flying()
            && !owner.is_in_water()
            && !owner.is_in_powder_snow();
        !rider.is_ordered_to_sit() && owner_that_can_be_sat_on && rider.can_sit_on_shoulder()
    }

    fn is_interruptable(&self) -> bool {
        !self.is_sitting_on_shoulder
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.is_sitting_on_shoulder = false;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if self.is_sitting_on_shoulder {
            return;
        }
        let Some(rider) = mob.as_shoulder_riding_entity() else {
            return;
        };
        if rider.is_in_sitting_pose() || rider.is_leashed() {
            return;
        }
        let Some(owner) = rider.owner() else {
            return;
        };
        let Some(player) = owner.as_player() else {
            return;
        };
        if mob.bounding_box().intersects(owner.bounding_box()) {
            self.is_sitting_on_shoulder = rider.set_entity_on_shoulder(player);
        }
    }
}
