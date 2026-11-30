//! Vanilla `SmoothSwimmingMoveControl` and `SmoothSwimmingLookControl`.

use glam::DVec3;
use steel_math::{DEG_TO_RAD, DEGREE_90, trig, wrap_degrees};
use steel_registry::vanilla_attributes;

use super::{MoveControlOperation, rotate_towards};
use crate::entity::mob::{control_degrees, rotlerp};
use crate::entity::{LivingTravelInput, Mob};

/// Below this squared distance the mob is at its wanted position.
const MIN_SPEED_SQR: f64 = 2.500_000_3e-7_f32 as f64;
/// Upward push while swimming, against water's sinking.
const WATER_BUOYANCY: f64 = 0.005;
/// Below this the vertical or horizontal offset counts as none.
const MIN_DELTA: f64 = 1.0e-5_f32 as f64;
/// Maximum pitch change per tick, in degrees.
const MAX_PITCH_TURN: f32 = 5.0;
/// Turns smaller than this keep full speed on land, in degrees.
const FULL_SPEED_TURN_THRESHOLD: f32 = 10.0;
/// Turns larger than this stop the mob on land, in degrees.
const STOP_TURN_THRESHOLD: f32 = 60.0;
/// Head tilt the swimming look control adds, in degrees.
const HEAD_TILT_X: f32 = 10.0;
const HEAD_TILT_Y: f32 = 20.0;
/// Body turn per tick towards a head turned past the limit, in degrees.
const BODY_CATCH_UP_SPEED: f32 = 4.0;
const LOOK_MIN_DELTA: f64 = 1.0e-5_f32 as f64;

/// Swims smoothly in water, pitching towards the target, and walks slower on land
/// while turning (vanilla `SmoothSwimmingMoveControl`).
///
/// Unlike the default move control, it never drops back to waiting: the mob keeps
/// moving towards its wanted position while its navigation runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothSwimmingMoveControl {
    max_turn_x: i32,
    max_turn_y: i32,
    in_water_speed_modifier: f32,
    outside_water_speed_modifier: f32,
    apply_gravity: bool,
}

impl SmoothSwimmingMoveControl {
    #[must_use]
    pub const fn new(
        max_turn_x: i32,
        max_turn_y: i32,
        in_water_speed_modifier: f32,
        outside_water_speed_modifier: f32,
        apply_gravity: bool,
    ) -> Self {
        Self {
            max_turn_x,
            max_turn_y,
            in_water_speed_modifier,
            outside_water_speed_modifier,
            apply_gravity,
        }
    }

    /// Runs one control tick for `mob`.
    pub fn tick<M: Mob + ?Sized>(&self, mob: &M) {
        if self.apply_gravity && mob.is_in_water() {
            mob.set_velocity(mob.velocity() + DVec3::new(0.0, WATER_BUOYANCY, 0.0));
        }

        let move_control = mob.mob_base().controls().lock().move_control;
        let navigating = !mob.mob_base().navigation().lock().is_done();
        if move_control.operation() != MoveControlOperation::MoveTo || !navigating {
            mob.set_mob_speed(0.0);
            mob.set_travel_input(LivingTravelInput::ZERO);
            return;
        }

        let delta = move_control.wanted_position() - mob.position();
        if delta.length_squared() < MIN_SPEED_SQR {
            let input = mob.travel_input();
            mob.set_travel_input(LivingTravelInput::new(
                input.sideways(),
                input.vertical(),
                0.0,
            ));
            return;
        }

        let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
        let y_rot = rotlerp(mob.rotation().0, y_rot_d, self.max_turn_y as f32);
        mob.base().set_y_rot(y_rot);
        mob.set_y_body_rot(y_rot);
        mob.set_y_head_rot(y_rot);
        let movement_speed = mob
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let speed = (move_control.speed_modifier() * movement_speed) as f32;
        if !mob.is_in_water() {
            let left_to_turn = wrap_degrees(y_rot - y_rot_d).abs();
            mob.set_mob_speed(
                speed
                    * self.outside_water_speed_modifier
                    * Self::turning_speed_factor(left_to_turn),
            );
            return;
        }

        mob.set_mob_speed(speed * self.in_water_speed_modifier);
        let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
        if delta.y.abs() > MIN_DELTA || horizontal.abs() > MIN_DELTA {
            let x_rot_d = -control_degrees(trig::atan2(delta.y, horizontal));
            let max_turn_x = self.max_turn_x as f32;
            let x_rot_d = wrap_degrees(x_rot_d).clamp(-max_turn_x, max_turn_x);
            mob.base()
                .set_x_rot(rotate_towards(mob.rotation().1, x_rot_d, MAX_PITCH_TURN));
        }

        let x_rot = mob.rotation().1 * DEG_TO_RAD;
        let input = mob.travel_input();
        mob.set_travel_input(LivingTravelInput::new(
            input.sideways(),
            -trig::sin(x_rot) * speed,
            trig::cos(x_rot) * speed,
        ));
    }

    fn turning_speed_factor(left_to_turn: f32) -> f32 {
        1.0 - ((left_to_turn - FULL_SPEED_TURN_THRESHOLD)
            / (STOP_TURN_THRESHOLD - FULL_SPEED_TURN_THRESHOLD))
            .clamp(0.0, 1.0)
    }
}

/// Looks around with a tilted head and lets the body follow slowly
/// (vanilla `SmoothSwimmingLookControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmoothSwimmingLookControl {
    max_y_rot_from_center: i32,
}

impl SmoothSwimmingLookControl {
    #[must_use]
    pub const fn new(max_y_rot_from_center: i32) -> Self {
        Self {
            max_y_rot_from_center,
        }
    }

    /// Runs one control tick for `mob`.
    pub fn tick<M: Mob + ?Sized>(self, mob: &M) {
        let look_control = {
            let mut controls = mob.mob_base().controls().lock();
            let look_control = controls.look_control;
            controls.look_control.tick_cooldown();
            look_control
        };

        if look_control.is_looking_at_target() {
            let wanted = look_control.wanted_position();
            let position = mob.position();
            let xd = wanted.x - position.x;
            let yd = wanted.y - mob.get_eye_y();
            let zd = wanted.z - position.z;
            if zd.abs() > LOOK_MIN_DELTA || xd.abs() > LOOK_MIN_DELTA {
                let y_rot_d = control_degrees(trig::atan2(zd, xd)) - DEGREE_90;
                mob.set_y_head_rot(rotate_towards(
                    mob.y_head_rot(),
                    y_rot_d + HEAD_TILT_Y,
                    look_control.y_max_rot_speed(),
                ));
            }
            let horizontal = (xd * xd + zd * zd).sqrt();
            if yd.abs() > LOOK_MIN_DELTA || horizontal.abs() > LOOK_MIN_DELTA {
                let x_rot_d = -control_degrees(trig::atan2(yd, horizontal));
                mob.base().set_x_rot(rotate_towards(
                    mob.rotation().1,
                    x_rot_d + HEAD_TILT_X,
                    look_control.x_max_rot_angle(),
                ));
            }
        } else {
            if mob.mob_base().navigation().lock().is_done() {
                mob.base()
                    .set_x_rot(rotate_towards(mob.rotation().1, 0.0, MAX_PITCH_TURN));
            }
            mob.set_y_head_rot(rotate_towards(
                mob.y_head_rot(),
                mob.y_body_rot(),
                look_control.y_max_rot_speed(),
            ));
        }

        let head_diff_body = wrap_degrees(mob.y_head_rot() - mob.y_body_rot());
        let max_from_center = self.max_y_rot_from_center as f32;
        if head_diff_body < -max_from_center {
            mob.set_y_body_rot(mob.y_body_rot() - BODY_CATCH_UP_SPEED);
        } else if head_diff_body > max_from_center {
            mob.set_y_body_rot(mob.y_body_rot() + BODY_CATCH_UP_SPEED);
        }
    }
}
