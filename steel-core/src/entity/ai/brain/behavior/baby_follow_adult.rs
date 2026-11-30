use std::sync::Arc;

use steel_utils::value_providers::UniformIntProvider;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present, registered,
};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, EntityMemoryValue, MemoryModuleType, WalkTarget};

/// Makes a baby walk to a nearby adult, staying within a follow range of it
/// (vanilla `BabyFollowAdult`).
pub struct BabyFollowAdult;

impl BabyFollowAdult {
    /// Follows `NEAREST_VISIBLE_ADULT` at its feet.
    pub fn create<E: LivingEntity>(
        follow_range: UniformIntProvider,
        speed_modifier: f32,
    ) -> impl BehaviorControl<E> {
        Self::create_following(
            follow_range,
            move |_| speed_modifier,
            &memory::NEAREST_VISIBLE_ADULT,
            false,
        )
    }

    /// Follows the entity in `nearest_visible_type`, aiming at its eyes when
    /// `target_eye` is set.
    pub fn create_following<E: LivingEntity, T: EntityMemoryValue>(
        follow_range: UniformIntProvider,
        speed_modifier: impl Fn(&E) -> f32 + Send + Sync,
        nearest_visible_type: &'static MemoryModuleType<T>,
        target_eye: bool,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(nearest_visible_type),
                registered(&memory::LOOK_TARGET),
                absent(&memory::WALK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (nearest_adult, look_target, walk_target)| {
                if !ctx.body.is_baby() {
                    return false;
                }

                let adult = nearest_adult.get().shared_entity();
                let distance_sqr = adult.distance_to_sqr(ctx.body.position());
                let max_distance = f64::from(follow_range.max_inclusive + 1);
                let min_distance = f64::from(follow_range.min_inclusive);
                if distance_sqr >= max_distance * max_distance
                    || distance_sqr < min_distance * min_distance
                {
                    return false;
                }

                let brain = ctx.brain();
                look_target.set(
                    brain,
                    EntityTracker::with_target_eye_height(Arc::clone(&adult), true, target_eye)
                        .into(),
                );
                walk_target.set(
                    brain,
                    WalkTarget::new(
                        EntityTracker::with_target_eye_height(adult, target_eye, target_eye).into(),
                        speed_modifier(ctx.body),
                        follow_range.min_inclusive - 1,
                    ),
                );
                true
            },
        )
    }
}
