//! Vanilla `DolphinJumpGoal`: leaps out of open water and dives back in.

use std::f32::consts::PI;

use glam::DVec3;
use steel_math::angle::DEGREE_180;
use steel_math::wrap_degrees;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::sound_events;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::BlockPos;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};
use crate::fluid::get_fluid_state_from_block;
use crate::world::World;

/// Vanilla `STEPS_TO_CHECK`: the steps ahead that must be open water under open air.
const STEPS_TO_CHECK: [i32; 6] = [0, 1, 4, 5, 6, 7];
/// Horizontal and upward push of the leap.
const LEAP_HORIZONTAL_SPEED: f64 = 0.6;
const LEAP_UP_SPEED: f64 = 0.7;
/// Below this squared vertical speed the leap has peaked or leveled out.
const LEVEL_VERTICAL_SPEED_SQR: f64 = 0.03_f32 as f64;
/// Pitches below this many degrees count as level.
const LEVEL_PITCH: f32 = 10.0;
/// How far the pitch eases back to level each tick once the leap levels out.
const PITCH_EASE: f32 = 0.2;
/// Below this speed the dolphin keeps its pitch.
const MIN_TURN_SPEED: f64 = 1.0e-5_f32 as f64;
const JUMP_SOUND_VOLUME: f32 = 1.0;
const JUMP_SOUND_PITCH: f32 = 1.0;

/// Leaps out of the water once in a while when the way ahead is clear.
pub(crate) struct DolphinJumpGoal {
    interval: i32,
    breached: bool,
}

impl DolphinJumpGoal {
    #[must_use]
    pub(crate) const fn new(interval: i32) -> Self {
        Self {
            interval: reduced_tick_delay(interval),
            breached: false,
        }
    }

    fn water_is_clear(world: &World, pos: BlockPos) -> bool {
        let state = world.get_block_state(pos);
        get_fluid_state_from_block(state).is_water()
            && !state.get_block().has_tag(&BlockTag::BLOCKS_DOLPHIN_JUMP)
    }

    fn surface_is_clear(world: &World, pos: BlockPos) -> bool {
        world.get_block_state(pos.above()).is_air()
            && world.get_block_state(pos.above().above()).is_air()
    }
}

impl Goal for DolphinJumpGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::JUMP
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if rand::random_range(0..self.interval) != 0 {
            return false;
        }
        let Some(world) = mob.level() else {
            return false;
        };
        let (step_x, _, step_z) = mob.motion_direction().offset();
        let pos = mob.block_position();
        STEPS_TO_CHECK.iter().all(|&step| {
            let ahead = pos.offset(step_x * step, 0, step_z * step);
            Self::water_is_clear(&world, ahead) && Self::surface_is_clear(&world, ahead)
        })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let y_speed = mob.velocity().y;
        let pitch = mob.rotation().1;
        (y_speed * y_speed >= LEVEL_VERTICAL_SPEED_SQR
            || pitch == 0.0
            || pitch.abs() >= LEVEL_PITCH
            || !mob.is_in_water())
            && !mob.on_ground()
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let (step_x, _, step_z) = mob.motion_direction().offset();
        mob.set_velocity(
            mob.velocity()
                + DVec3::new(
                    f64::from(step_x) * LEAP_HORIZONTAL_SPEED,
                    LEAP_UP_SPEED,
                    f64::from(step_z) * LEAP_HORIZONTAL_SPEED,
                ),
        );
        mob.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        mob.base().set_x_rot(0.0);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let already_breached = self.breached;
        if !already_breached && let Some(world) = mob.level() {
            self.breached =
                get_fluid_state_from_block(world.get_block_state(mob.block_position())).is_water();
        }
        if self.breached && !already_breached {
            mob.play_sound(
                &sound_events::ENTITY_DOLPHIN_JUMP,
                JUMP_SOUND_VOLUME,
                JUMP_SOUND_PITCH,
            );
        }

        let movement = mob.velocity();
        let pitch = mob.rotation().1;
        if movement.y * movement.y < LEVEL_VERTICAL_SPEED_SQR && pitch != 0.0 {
            // Vanilla `Mth.rotLerp(PITCH_EASE, pitch, 0.0F)`.
            mob.base()
                .set_x_rot(pitch + PITCH_EASE * wrap_degrees(-pitch));
        } else if movement.length() > MIN_TURN_SPEED {
            let horizontal = (movement.x * movement.x + movement.z * movement.z).sqrt();
            let rotation = (-movement.y).atan2(horizontal) * f64::from(DEGREE_180) / f64::from(PI);
            mob.base().set_x_rot(rotation as f32);
        }
    }
}
