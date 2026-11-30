use glam::DVec3;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_data::EntityPose;
use steel_registry::sound_event::SoundEventRef;
use steel_utils::value_providers::UniformIntProvider;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Vanilla `LongJumpMidJump.TIME_OUT_DURATION`, in ticks.
pub const TIME_OUT_DURATION: i32 = 100;
/// Horizontal velocity kept on landing.
const LANDING_HORIZONTAL_DAMPING: f32 = 0.1;
const LANDING_VOLUME: f32 = 2.0;
const LANDING_PITCH: f32 = 1.0;

/// Keeps a long jump airborne without friction until it lands (vanilla `LongJumpMidJump`).
pub struct LongJumpMidJump {
    time_between_long_jumps: UniformIntProvider,
    landing_sound: SoundEventRef,
}

impl LongJumpMidJump {
    /// Lands with `landing_sound`, then waits `time_between_long_jumps` before jumping again.
    #[must_use]
    pub fn new(
        time_between_long_jumps: UniformIntProvider,
        landing_sound: SoundEventRef,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::LONG_JUMP_MID_JUMP.key(), MemoryStatus::ValuePresent),
            ],
            TIME_OUT_DURATION,
            Self {
                time_between_long_jumps,
                landing_sound,
            },
        )
    }
}

impl<E: Mob> BehaviorHooks<E> for LongJumpMidJump {
    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        !ctx.body.on_ground()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.body.set_discard_friction(true);
        ctx.body.set_pose(EntityPose::LongJumping);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        if body.on_ground() {
            let damping = f64::from(LANDING_HORIZONTAL_DAMPING);
            body.set_velocity(body.velocity() * DVec3::new(damping, 1.0, damping));
            ctx.world.play_sound_at(
                self.landing_sound,
                SoundSource::Neutral,
                body.position(),
                LANDING_VOLUME,
                LANDING_PITCH,
                None,
            );
        }

        body.set_discard_friction(false);
        body.set_pose(EntityPose::Standing);
        let brain = ctx.brain();
        brain.erase_memory(&memory::LONG_JUMP_MID_JUMP);
        brain.set_memory(
            &memory::LONG_JUMP_COOLDOWN_TICKS,
            BehaviorUtils::sample(self.time_between_long_jumps),
        );
    }
}
