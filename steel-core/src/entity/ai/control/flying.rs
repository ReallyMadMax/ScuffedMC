//! Vanilla `FlyingMoveControl`.

use steel_math::{DEGREE_90, trig};
use steel_registry::vanilla_attributes;

use super::MoveControlOperation;
use crate::entity::mob::{control_degrees, rotlerp};
use crate::entity::{LivingTravelInput, Mob};

/// Below this squared distance the mob is at its wanted position.
const MIN_SPEED_SQR: f64 = 2.500_000_3e-7_f32 as f64;
/// Below this the vertical or horizontal offset counts as none.
const MIN_DELTA: f64 = 1.0e-5_f32 as f64;

/// Flies straight at the wanted position, pitching towards it, with gravity off
/// while moving (vanilla `FlyingMoveControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlyingMoveControl {
    max_turn: i32,
    hovers_in_place: bool,
}

impl FlyingMoveControl {
    /// Pitches at most `max_turn` degrees per tick; mobs that `hovers_in_place` keep
    /// gravity off while waiting.
    #[must_use]
    pub const fn new(max_turn: i32, hovers_in_place: bool) -> Self {
        Self {
            max_turn,
            hovers_in_place,
        }
    }

    /// Runs one control tick for `mob`.
    pub fn tick<M: Mob + ?Sized>(self, mob: &M) {
        let move_control = {
            let mut controls = mob.mob_base().controls().lock();
            let move_control = controls.move_control;
            if move_control.operation() == MoveControlOperation::MoveTo {
                controls.move_control.set_wait();
            }
            move_control
        };

        if move_control.operation() != MoveControlOperation::MoveTo {
            if !self.hovers_in_place {
                mob.set_no_gravity(false);
            }
            Self::stop_vertical_and_forward_input(mob);
            return;
        }

        mob.set_no_gravity(true);
        let delta = move_control.wanted_position() - mob.position();
        if delta.length_squared() < MIN_SPEED_SQR {
            Self::stop_vertical_and_forward_input(mob);
            return;
        }

        let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
        mob.base()
            .set_y_rot(rotlerp(mob.rotation().0, y_rot_d, DEGREE_90));
        let speed_attribute = if mob.on_ground() {
            vanilla_attributes::MOVEMENT_SPEED
        } else {
            vanilla_attributes::FLYING_SPEED
        };
        let attribute_speed = mob.attributes().lock().required_value(speed_attribute);
        let speed = (move_control.speed_modifier() * attribute_speed) as f32;
        mob.set_mob_speed(speed);

        let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
        if delta.y.abs() > MIN_DELTA || horizontal.abs() > MIN_DELTA {
            let x_rot_d = -control_degrees(trig::atan2(delta.y, horizontal));
            mob.base()
                .set_x_rot(rotlerp(mob.rotation().1, x_rot_d, self.max_turn as f32));
            let input = mob.travel_input();
            let vertical = if delta.y > 0.0 { speed } else { -speed };
            mob.set_travel_input(LivingTravelInput::new(
                input.sideways(),
                vertical,
                input.forward(),
            ));
        }
    }

    /// Vanilla `setYya(0)` and `setZza(0)`.
    fn stop_vertical_and_forward_input<M: Mob + ?Sized>(mob: &M) {
        let input = mob.travel_input();
        mob.set_travel_input(LivingTravelInput::new(input.sideways(), 0.0, 0.0));
    }
}

#[cfg(test)]
mod tests;
