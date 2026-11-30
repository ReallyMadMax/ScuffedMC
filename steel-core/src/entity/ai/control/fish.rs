//! Vanilla `AbstractFish.FishMoveControl`.

use glam::DVec3;
use steel_math::{DEGREE_90, trig};
use steel_registry::vanilla_attributes;

use super::MoveControlOperation;
use crate::entity::Mob;
use crate::entity::mob::{control_degrees, rotlerp};

/// Upward push while the fish's eyes are in water, against its sinking.
const WATER_BUOYANCY: f64 = 0.005;
/// How far the speed moves towards the wanted speed each tick.
const SPEED_LERP: f32 = 0.125;
/// Vertical speed per unit of speed towards the wanted height.
const VERTICAL_SPEED_FACTOR: f64 = 0.1;
/// Maximum yaw change per tick, in degrees.
const MAX_TURN: f32 = 90.0;

/// Swims straight at the wanted position, easing into the wanted speed.
///
/// Unlike the default move control, it never drops back to waiting: the fish keeps
/// swimming towards its wanted position while its navigation runs.
pub struct FishMoveControl;

impl FishMoveControl {
    /// Runs one control tick for `mob`.
    pub fn tick<M: Mob + ?Sized>(mob: &M) {
        if mob.is_eye_in_water() {
            mob.set_velocity(mob.velocity() + DVec3::new(0.0, WATER_BUOYANCY, 0.0));
        }

        let move_control = mob.mob_base().controls().lock().move_control;
        let navigating = !mob.mob_base().navigation().lock().is_done();
        if move_control.operation() != MoveControlOperation::MoveTo || !navigating {
            mob.set_mob_speed(0.0);
            return;
        }

        let movement_speed = mob
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let target_speed = (move_control.speed_modifier() * movement_speed) as f32;
        let speed = mob.get_speed();
        mob.set_mob_speed(speed + SPEED_LERP * (target_speed - speed));

        let delta = move_control.wanted_position() - mob.position();
        if delta.y != 0.0 {
            let distance = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
            let lift = f64::from(mob.get_speed()) * (delta.y / distance) * VERTICAL_SPEED_FACTOR;
            mob.set_velocity(mob.velocity() + DVec3::new(0.0, lift, 0.0));
        }
        if delta.x != 0.0 || delta.z != 0.0 {
            let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
            let y_rot = rotlerp(mob.rotation().0, y_rot_d, MAX_TURN);
            mob.base().set_y_rot(y_rot);
            mob.set_y_body_rot(y_rot);
        }
    }
}
