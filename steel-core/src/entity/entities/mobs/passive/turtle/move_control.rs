//! Vanilla `Turtle.TurtleMoveControl`.

use glam::DVec3;
use steel_math::{DEGREE_90, trig};
use steel_registry::vanilla_attributes;

use super::TurtleEntity;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::mob::{control_degrees, rotlerp};
use crate::entity::{AgeableMob, Entity, LivingEntity, Mob};

/// Upward push while in water, against the turtle's sinking.
const WATER_BUOYANCY: f64 = 0.005;
/// Farther than this from home, a swimming turtle slows down.
const SLOW_SWIM_HOME_DISTANCE: f64 = 16.0;
/// Speed divisors and floors in water, for babies in water and on land.
const FAR_FROM_HOME_SPEED_DIVISOR: f32 = 2.0;
const FAR_FROM_HOME_MIN_SPEED: f32 = 0.08;
const BABY_SWIM_SPEED_DIVISOR: f32 = 3.0;
const BABY_SWIM_MIN_SPEED: f32 = 0.06;
const LAND_SPEED_DIVISOR: f32 = 2.0;
const LAND_MIN_SPEED: f32 = 0.06;
/// Below this distance from the wanted position, the turtle stops.
const MIN_DISTANCE: f64 = 1.0e-5_f32 as f64;
/// How far the speed moves towards the wanted speed each tick.
const SPEED_LERP: f32 = 0.125;
/// Vertical speed per unit of speed towards the wanted height.
const VERTICAL_SPEED_FACTOR: f64 = 0.1;
/// Maximum yaw change per tick, in degrees.
const MAX_TURN: f32 = 90.0;

/// Steers the turtle straight at its wanted position, slow on land and far from home.
pub(super) struct TurtleMoveControl;

impl TurtleMoveControl {
    /// Vanilla `updateSpeed`.
    fn update_speed(turtle: &TurtleEntity) {
        if turtle.is_in_water() {
            turtle.set_velocity(turtle.velocity() + DVec3::new(0.0, WATER_BUOYANCY, 0.0));
            if !turtle
                .home_pos()
                .closer_to_center_than(turtle.position(), SLOW_SWIM_HOME_DISTANCE)
            {
                turtle.set_mob_speed(
                    (turtle.get_speed() / FAR_FROM_HOME_SPEED_DIVISOR).max(FAR_FROM_HOME_MIN_SPEED),
                );
            }
            if AgeableMob::is_baby(turtle) {
                turtle.set_mob_speed(
                    (turtle.get_speed() / BABY_SWIM_SPEED_DIVISOR).max(BABY_SWIM_MIN_SPEED),
                );
            }
        } else if turtle.on_ground() {
            turtle.set_mob_speed((turtle.get_speed() / LAND_SPEED_DIVISOR).max(LAND_MIN_SPEED));
        }
    }

    /// Runs one control tick for `turtle`.
    pub(super) fn tick(turtle: &TurtleEntity) {
        Self::update_speed(turtle);
        let move_control = turtle.mob_base().controls().lock().move_control;
        let navigating = !turtle.mob_base().navigation().lock().is_done();
        if move_control.operation() != MoveControlOperation::MoveTo || !navigating {
            turtle.set_mob_speed(0.0);
            return;
        }

        let delta = move_control.wanted_position() - turtle.position();
        let distance = delta.length();
        if distance < MIN_DISTANCE {
            turtle.set_mob_speed(0.0);
            return;
        }

        let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
        let y_rot = rotlerp(turtle.rotation().0, y_rot_d, MAX_TURN);
        turtle.base().set_y_rot(y_rot);
        turtle.set_y_body_rot(y_rot);
        let movement_speed = turtle
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let target_speed = (move_control.speed_modifier() * movement_speed) as f32;
        let speed = turtle.get_speed();
        turtle.set_mob_speed(speed + SPEED_LERP * (target_speed - speed));
        let lift = f64::from(turtle.get_speed()) * (delta.y / distance) * VERTICAL_SPEED_FACTOR;
        turtle.set_velocity(turtle.velocity() + DVec3::new(0.0, lift, 0.0));
    }
}
