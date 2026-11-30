//! The happy ghast's swappable move and look controls.

use steel_math::{RAD_TO_DEG, trig, wrap_degrees_90};

use super::HappyGhastEntity;
use crate::entity::ai::control::{FlyingMoveControl, GhastMoveControl, face_movement_direction};
use crate::entity::{Entity, LivingEntity, Mob};

/// The move control vanilla installs for adults and for babies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HappyGhastMoveControl {
    Ghast(GhastMoveControl),
    Flying(FlyingMoveControl),
}

/// The look control vanilla installs for adults and for babies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HappyGhastLookControl {
    /// Vanilla `HappyGhast.HappyGhastLookControl`.
    HappyGhast,
    /// Vanilla's default `LookControl`.
    Default,
}

impl HappyGhastEntity {
    pub(super) fn tick_happy_ghast_move_control(&self) {
        let move_control = self.state.lock().move_control;
        match move_control {
            HappyGhastMoveControl::Ghast(mut ghast) => {
                ghast.tick(self, self.is_on_still_timeout());
                let mut state = self.state.lock();
                if matches!(state.move_control, HappyGhastMoveControl::Ghast(_)) {
                    state.move_control = HappyGhastMoveControl::Ghast(ghast);
                }
            }
            HappyGhastMoveControl::Flying(flying) => flying.tick(self),
        }
    }

    pub(super) fn tick_happy_ghast_look_control(&self) {
        let look_control = self.state.lock().look_control;
        if look_control == HappyGhastLookControl::Default {
            self.mob_tick_look_control();
            return;
        }

        if self.is_on_still_timeout() {
            // Snaps its yaw to the nearest quarter turn.
            let y_rot = self.rotation().0;
            self.base.set_y_rot(y_rot - wrap_degrees_90(y_rot));
            self.set_y_head_rot(self.rotation().0);
            return;
        }

        let look_at = {
            let mut controls = self.mob_base.controls().lock();
            let look_control = controls.look_control;
            controls
                .look_control
                .tick_cooldown()
                .then(|| look_control.wanted_position())
        };
        let Some(wanted) = look_at else {
            face_movement_direction(self);
            return;
        };
        let position = self.position();
        let y_rot =
            -(trig::atan2(wanted.x - position.x, wanted.z - position.z) as f32) * RAD_TO_DEG;
        self.base.set_y_rot(y_rot);
        self.set_y_body_rot(y_rot);
        self.set_y_head_rot(y_rot);
    }
}
