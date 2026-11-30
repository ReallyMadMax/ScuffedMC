//! Vanilla `Rabbit.RabbitMoveControl` and `Rabbit.RabbitJumpControl`, and the hop timing in
//! `Rabbit.customServerAiStep`: a rabbit only moves while it hops, and rests between hops.
//!
//! Vanilla's `RabbitJumpControl.canJump` flag is only ever written, never read for anything
//! that changes behavior, so Steel does not keep it.

use glam::DVec3;
use steel_math::trig;
use steel_registry::RabbitVariant;

use super::RabbitEntity;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::navigation::path_move_target;
use crate::entity::mob::control_degrees;
use crate::entity::{Entity, LivingEntity, Mob};

/// Vanilla `RabbitMoveControl.setWantedPosition`: a swimming rabbit always paddles at this
/// speed.
const IN_WATER_SPEED: f64 = 1.5;
/// Vanilla `Rabbit.JUMP_DELAY_TICKS` and `PANIC_JUMP_DELAY_TICKS`: a landed rabbit rests
/// this long before hopping again, shorter once it moves at [`super::FLEE_SPEED`].
const JUMP_DELAY_TICKS: i32 = 10;
const PANIC_JUMP_DELAY_TICKS: i32 = 3;
/// Vanilla `Rabbit.JUMP_DURATION_IN_TICKS`.
const JUMP_DURATION_TICKS: i32 = 15;
/// Vanilla `customServerAiStep`: the killer bunny pounces on a target this close, squared.
const POUNCE_DISTANCE_SQR: f64 = 16.0;
/// Vanilla `facePoint`'s turn from the movement angle to the rabbit's heading.
const FACING_OFFSET_DEGREES: f32 = 90.0;

/// The rabbit's own move control.
pub(super) struct RabbitMoveControl;

impl RabbitMoveControl {
    /// Vanilla `RabbitMoveControl.tick`: a rabbit on the ground stops until it hops, and
    /// moves at its last wanted speed in the air.
    pub(super) fn tick(rabbit: &RabbitEntity) {
        let (wants_jump, operation) = {
            let controls = rabbit.mob_base().controls().lock();
            (
                controls.jump_control.wants_jump(),
                controls.move_control.operation(),
            )
        };
        if rabbit.on_ground() && !rabbit.is_jumping() && !wants_jump {
            rabbit.set_speed_modifier(0.0);
        } else if matches!(
            operation,
            MoveControlOperation::MoveTo | MoveControlOperation::Jumping
        ) {
            rabbit.set_speed_modifier(rabbit.next_jump_speed());
        }
        rabbit.mob_tick_move_control();
    }

    /// Vanilla `RabbitMoveControl.setWantedPosition`: remembers the last real speed for the
    /// next hop.
    pub(super) fn set_wanted_position(rabbit: &RabbitEntity, position: DVec3, speed: f64) {
        let speed = if rabbit.is_in_water() {
            IN_WATER_SPEED
        } else {
            speed
        };
        rabbit
            .mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_position(position, speed);
        if speed > 0.0 {
            rabbit.set_next_jump_speed(speed);
        }
    }
}

impl RabbitEntity {
    /// Vanilla `Rabbit.setSpeedModifier`: the navigation's speed and the move control's.
    pub(super) fn set_speed_modifier(&self, speed: f64) {
        self.mob_base()
            .navigation()
            .lock()
            .set_speed_modifier(speed);
        let wanted = self
            .mob_base()
            .controls()
            .lock()
            .move_control
            .wanted_position();
        RabbitMoveControl::set_wanted_position(self, wanted, speed);
    }

    /// Starts a hop, which lasts [`JUMP_DURATION_TICKS`].
    pub(super) fn start_jumping(&self) {
        self.set_jumping(true);
        let mut state = self.state.lock();
        state.jump_duration = JUMP_DURATION_TICKS;
        state.jump_ticks = 0;
    }

    /// Turns the rabbit to face `x`, `z`.
    fn face_point(&self, x: f64, z: f64) {
        let position = self.position();
        self.base().set_y_rot(
            control_degrees(trig::atan2(z - position.z, x - position.x)) - FACING_OFFSET_DEGREES,
        );
    }

    /// Where the rabbit heads: its path's next step, or the move control's wanted spot.
    fn next_hop_target(&self) -> DVec3 {
        let width = self.base().dimensions().width;
        let path_target = self
            .mob_base()
            .navigation()
            .lock()
            .path()
            .filter(|path| !path.is_done())
            .and_then(|path| path_move_target(path, width));
        path_target.unwrap_or_else(|| {
            self.mob_base()
                .controls()
                .lock()
                .move_control
                .wanted_position()
        })
    }

    /// The hop timing of vanilla `customServerAiStep`.
    pub(super) fn tick_hopping(&self) {
        {
            let mut state = self.state.lock();
            if state.jump_delay_ticks > 0 {
                state.jump_delay_ticks -= 1;
            }
            if state.more_carrot_ticks > 0 {
                state.more_carrot_ticks =
                    (state.more_carrot_ticks - rand::random_range(0..3)).max(0);
            }
        }

        if self.on_ground() {
            if !self.state.lock().was_on_ground {
                self.set_jumping(false);
                self.set_landing_delay();
            }
            if self.variant() == RabbitVariant::Evil && self.jump_delay_ticks() == 0 {
                self.pounce_on_close_target();
            }
            let (wants_jump, has_wanted) = {
                let controls = self.mob_base().controls().lock();
                (
                    controls.jump_control.wants_jump(),
                    controls.move_control.operation() == MoveControlOperation::MoveTo,
                )
            };
            if !wants_jump && has_wanted && self.jump_delay_ticks() == 0 {
                let target = self.next_hop_target();
                self.face_point(target.x, target.z);
                self.start_jumping();
            }
        }

        self.state.lock().was_on_ground = self.on_ground();
    }

    /// The killer bunny hops straight at a target in reach.
    fn pounce_on_close_target(&self) {
        let Some(target) = self.target() else {
            return;
        };
        let target_position = target.position();
        if self.position().distance_squared(target_position) >= POUNCE_DISTANCE_SQR {
            return;
        }
        self.face_point(target_position.x, target_position.z);
        let speed = self
            .mob_base()
            .controls()
            .lock()
            .move_control
            .speed_modifier();
        RabbitMoveControl::set_wanted_position(self, target_position, speed);
        self.start_jumping();
        self.state.lock().was_on_ground = true;
    }

    /// A landed rabbit rests before its next hop, shorter at a run.
    fn set_landing_delay(&self) {
        let speed = self
            .mob_base()
            .controls()
            .lock()
            .move_control
            .speed_modifier();
        self.state.lock().jump_delay_ticks = if speed < super::FLEE_SPEED {
            JUMP_DELAY_TICKS
        } else {
            PANIC_JUMP_DELAY_TICKS
        };
    }

    fn jump_delay_ticks(&self) -> i32 {
        self.state.lock().jump_delay_ticks
    }

    /// The end of vanilla `Rabbit.aiStep`: a hop lasts [`JUMP_DURATION_TICKS`].
    pub(super) fn tick_jump_duration(&self) {
        let finished = {
            let mut state = self.state.lock();
            if state.jump_ticks != state.jump_duration {
                state.jump_ticks += 1;
                false
            } else if state.jump_duration != 0 {
                state.jump_ticks = 0;
                state.jump_duration = 0;
                true
            } else {
                false
            }
        };
        if finished {
            self.set_jumping(false);
        }
    }
}
