//! Vanilla `Drowned.DrownedMoveControl`: swims straight at the wanted position while
//! the drowned wants to swim, else walks with the default control.

use glam::DVec3;
use steel_math::{DEGREE_90, trig};
use steel_registry::vanilla_attributes;

use super::DrownedEntity;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::mob::{control_degrees, rotlerp};
use crate::entity::{Entity, LivingEntity, Mob};

/// Upward drift towards a higher target, or while heading for land.
const RISE_SPEED: f64 = 0.002;
/// Out of the swim, a drowned not on the ground sinks by this much more.
const SINK_SPEED: f64 = 0.008;
/// How far the speed moves towards the wanted speed each tick.
const SPEED_LERP: f32 = 0.125;
/// Horizontal and vertical speed per unit of speed and direction.
const HORIZONTAL_SPEED_FACTOR: f64 = 0.005;
const VERTICAL_SPEED_FACTOR: f64 = 0.1;
/// Maximum yaw change per tick, in degrees.
const MAX_TURN: f32 = 90.0;

/// Runs one control tick for `drowned`.
pub(super) fn tick(drowned: &DrownedEntity) {
    if !(drowned.wants_to_swim() && drowned.is_in_water()) {
        if !drowned.on_ground() {
            drowned.set_velocity(drowned.velocity() - DVec3::new(0.0, SINK_SPEED, 0.0));
        }
        drowned.mob_tick_move_control();
        return;
    }

    let rising_target = drowned
        .target()
        .is_some_and(|target| target.position().y > drowned.position().y);
    if rising_target || drowned.is_searching_for_land() {
        drowned.set_velocity(drowned.velocity() + DVec3::new(0.0, RISE_SPEED, 0.0));
    }

    let move_control = drowned.mob_base().controls().lock().move_control;
    let navigation_done = drowned.mob_base().navigation().lock().is_done();
    if move_control.operation() != MoveControlOperation::MoveTo || navigation_done {
        drowned.set_mob_speed(0.0);
        return;
    }

    let delta = move_control.wanted_position() - drowned.position();
    let distance = delta.length();
    let yd = delta.y / distance;
    let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
    let y_rot = rotlerp(drowned.rotation().0, y_rot_d, MAX_TURN);
    drowned.base().set_y_rot(y_rot);
    drowned.set_y_body_rot(y_rot);
    let movement_speed = drowned
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MOVEMENT_SPEED);
    let target_speed = (move_control.speed_modifier() * movement_speed) as f32;
    let speed = drowned.get_speed();
    let new_speed = speed + SPEED_LERP * (target_speed - speed);
    drowned.set_mob_speed(new_speed);
    let new_speed = f64::from(new_speed);
    drowned.set_velocity(
        drowned.velocity()
            + DVec3::new(
                new_speed * delta.x * HORIZONTAL_SPEED_FACTOR,
                new_speed * yd * VERTICAL_SPEED_FACTOR,
                new_speed * delta.z * HORIZONTAL_SPEED_FACTOR,
            ),
    );
}
