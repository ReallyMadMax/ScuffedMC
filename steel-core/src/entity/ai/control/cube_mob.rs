//! Vanilla `AbstractCubeMob.CubeMobMoveControl`: cube mobs turn towards a chosen
//! direction and hop forward on a timer instead of walking to a wanted position.

use steel_registry::vanilla_attributes;

use super::MoveControlOperation;
use crate::entity::mob::rotlerp;
use crate::entity::{AbstractCubeMob, LivingTravelInput};

/// Maximum body turn per tick towards the chosen direction, in degrees.
const MAX_TURN: f32 = 90.0;
/// An aggressive cube waits this many times less between hops.
const AGGRESSIVE_JUMP_DELAY_DIVISOR: i32 = 3;

/// The direction and hop timer a cube mob moves by.
///
/// The speed and whether to move this tick live in the mob's regular move control, as
/// vanilla's subclass keeps them in its `MoveControl` fields, so navigation still drives
/// it through `setWantedPosition`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubeMobMoveControl {
    y_rot: f32,
    jump_delay: i32,
    is_aggressive: bool,
}

impl CubeMobMoveControl {
    /// Vanilla starts from `180 * yRot / PI` of the freshly constructed mob, whose yaw is
    /// still zero.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            y_rot: 0.0,
            jump_delay: 0,
            is_aggressive: false,
        }
    }

    /// Faces the cube towards `y_rot`; aggressive cubes hop three times as often.
    pub const fn set_direction(&mut self, y_rot: f32, is_aggressive: bool) {
        self.y_rot = y_rot;
        self.is_aggressive = is_aggressive;
    }

    /// Runs one control tick for `mob`.
    pub fn tick<M: AbstractCubeMob + ?Sized>(mob: &M) {
        let y_rot = mob.cube_mob_base().move_control().lock().y_rot;
        let new_y_rot = rotlerp(mob.rotation().0, y_rot, MAX_TURN);
        mob.base().set_y_rot(new_y_rot);
        mob.set_y_head_rot(new_y_rot);
        mob.set_y_body_rot(new_y_rot);

        let move_control = {
            let mut controls = mob.mob_base().controls().lock();
            let move_control = controls.move_control;
            if move_control.operation() == MoveControlOperation::MoveTo {
                controls.move_control.set_wait();
            }
            move_control
        };
        if move_control.operation() != MoveControlOperation::MoveTo {
            let input = mob.travel_input();
            mob.set_travel_input(LivingTravelInput::new(
                input.sideways(),
                input.vertical(),
                0.0,
            ));
            return;
        }

        let movement_speed = mob
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        mob.set_mob_speed((move_control.speed_modifier() * movement_speed) as f32);
        if !mob.on_ground() {
            return;
        }

        let jump = {
            let mut control = mob.cube_mob_base().move_control().lock();
            let jump_delay = control.jump_delay;
            control.jump_delay -= 1;
            jump_delay <= 0
        };
        if !jump {
            let input = mob.travel_input();
            mob.set_travel_input(LivingTravelInput::new(0.0, input.vertical(), 0.0));
            mob.set_mob_speed(0.0);
            return;
        }

        let mut jump_delay = mob.jump_delay();
        {
            let mut control = mob.cube_mob_base().move_control().lock();
            if control.is_aggressive {
                jump_delay /= AGGRESSIVE_JUMP_DELAY_DIVISOR;
            }
            control.jump_delay = jump_delay;
        }
        mob.jump_control_jump();
        if mob.do_play_jump_sound() {
            mob.play_sound(mob.jump_sound(), mob.sound_volume(), mob.sound_pitch());
        }
    }
}

impl Default for CubeMobMoveControl {
    fn default() -> Self {
        Self::new()
    }
}
