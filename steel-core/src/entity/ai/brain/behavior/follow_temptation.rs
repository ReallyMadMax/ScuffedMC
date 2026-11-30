use super::{Behavior, BehaviorContext, BehaviorHooks, EntityTracker};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::{Entity, PathfinderMob};

/// Vanilla `FollowTemptation.TEMPTATION_COOLDOWN`, in brain ticks.
pub const TEMPTATION_COOLDOWN: i32 = 100;
/// Vanilla `FollowTemptation.DEFAULT_CLOSE_ENOUGH_DIST`, in blocks.
pub const DEFAULT_CLOSE_ENOUGH_DIST: f64 = 2.5;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 2;

/// Follows the player holding a temptation, then cools down (vanilla `FollowTemptation`).
pub struct FollowTemptation<E: ?Sized> {
    speed_modifier: fn(&E) -> f32,
    close_enough_distance: fn(&E) -> f64,
    look_in_the_eyes: bool,
}

impl<E: PathfinderMob> FollowTemptation<E> {
    /// Follows at `speed_modifier`, stopping within [`DEFAULT_CLOSE_ENOUGH_DIST`] blocks.
    #[must_use]
    pub fn new(speed_modifier: fn(&E) -> f32) -> Behavior<Self> {
        Self::with_close_enough_distance(speed_modifier, |_| DEFAULT_CLOSE_ENOUGH_DIST, false)
    }

    /// Follows at `speed_modifier`, stopping within `close_enough_distance` blocks and
    /// walking to the player's eyes when `look_in_the_eyes` is set.
    #[must_use]
    pub fn with_close_enough_distance(
        speed_modifier: fn(&E) -> f32,
        close_enough_distance: fn(&E) -> f64,
        look_in_the_eyes: bool,
    ) -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (
                    memory::TEMPTATION_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::TEMPTING_PLAYER.key(), MemoryStatus::ValuePresent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
            ],
            Self {
                speed_modifier,
                close_enough_distance,
                look_in_the_eyes,
            },
        )
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for FollowTemptation<E> {
    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let brain = ctx.brain();
        brain.has_memory_value(&memory::TEMPTING_PLAYER)
            && !brain.has_memory_value(&memory::BREED_TARGET)
            && !brain.has_memory_value(&memory::IS_PANICKING)
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        brain.set_memory(&memory::TEMPTATION_COOLDOWN_TICKS, TEMPTATION_COOLDOWN);
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::LOOK_TARGET);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        let Some(player) = brain.get_memory(&memory::TEMPTING_PLAYER) else {
            return;
        };
        brain.set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(player.entity(), true).into(),
        );
        let close_enough = (self.close_enough_distance)(ctx.body);
        if player.player().distance_to_sqr(ctx.body.position()) < close_enough * close_enough {
            brain.erase_memory(&memory::WALK_TARGET);
        } else {
            brain.set_memory(
                &memory::WALK_TARGET,
                WalkTarget::new(
                    EntityTracker::with_target_eye_height(
                        player.entity(),
                        self.look_in_the_eyes,
                        self.look_in_the_eyes,
                    )
                    .into(),
                    (self.speed_modifier)(ctx.body),
                    WALK_TARGET_CLOSE_ENOUGH_DIST,
                ),
            );
        }
    }
}
