use glam::DVec3;
use steel_math::angle::wrap_degrees;
use steel_math::vector::direction_from_rotation;
use steel_utils::value_providers::UniformIntProvider;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, BlockPosTracker};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Pitch is clamped to straight up or down, in degrees.
const MAX_PITCH: f32 = 90.0;

/// Glances in a random direction now and then (vanilla `RandomLookAround`).
pub struct RandomLookAround {
    interval: UniformIntProvider,
    max_yaw: f32,
    min_pitch: f32,
    pitch_range: f32,
}

impl RandomLookAround {
    /// Looks up to `max_yaw` degrees aside, between `min_pitch` and `max_pitch`, then
    /// waits `interval` ticks before the next glance.
    #[must_use]
    pub fn new(
        interval: UniformIntProvider,
        max_yaw: f32,
        min_pitch: f32,
        max_pitch: f32,
    ) -> Behavior<Self> {
        debug_assert!(
            min_pitch <= max_pitch,
            "Minimum pitch is larger than maximum pitch! {min_pitch} > {max_pitch}"
        );
        Behavior::new(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::GAZE_COOLDOWN_TICKS.key(), MemoryStatus::ValueAbsent),
            ],
            Self {
                interval,
                max_yaw,
                min_pitch,
                pitch_range: max_pitch - min_pitch,
            },
        )
    }
}

impl<E: Mob> BehaviorHooks<E> for RandomLookAround {
    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let pitch = (rand::random::<f32>() * self.pitch_range + self.min_pitch)
            .clamp(-MAX_PITCH, MAX_PITCH);
        let rotation = wrap_degrees(
            body.rotation().0 + 2.0 * rand::random::<f32>() * self.max_yaw - self.max_yaw,
        );
        let position = body.position();
        let eye_position = DVec3::new(position.x, body.get_eye_y(), position.z);
        let look = eye_position + direction_from_rotation(pitch, rotation);
        let brain = ctx.brain();
        brain.set_memory(&memory::LOOK_TARGET, BlockPosTracker::at(look).into());
        brain.set_memory(
            &memory::GAZE_COOLDOWN_TICKS,
            BehaviorUtils::sample(self.interval),
        );
    }
}
