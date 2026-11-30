use std::sync::Arc;

use glam::DVec3;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, PositionTracker};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryModuleType, MemoryStatus};
use crate::world::World;

/// Vanilla `CLOSE_ENOUGH_DISTANCE_TO_TARGET`: items are thrown from this many blocks away.
const CLOSE_ENOUGH_DISTANCE_TO_TARGET: i32 = 3;

/// Throws an item from the body towards a position.
pub type ItemThrower<E> = fn(&Arc<World>, &E, DVec3);

/// Carries held items to a target and throws them there (vanilla `GoAndGiveItemsToTarget`).
pub struct GoAndGiveItemsToTarget<E: ?Sized> {
    target_position_getter: fn(&E) -> Option<PositionTracker>,
    speed_modifier: f32,
    item_thrower: ItemThrower<E>,
    cooldown_memory: &'static MemoryModuleType<i32>,
    cooldown_duration: i32,
    has_item_predicate: fn(&E) -> bool,
}

impl<E: LivingEntity> GoAndGiveItemsToTarget<E> {
    /// Walks at `speed_modifier` to the target `target_position_getter` finds while
    /// `has_item_predicate` holds, for at most `timeout_duration` ticks, throwing with
    /// `item_thrower` once close and then setting `cooldown_memory` to
    /// `cooldown_duration`.
    #[must_use]
    pub fn new(
        target_position_getter: fn(&E) -> Option<PositionTracker>,
        speed_modifier: f32,
        timeout_duration: i32,
        item_thrower: ItemThrower<E>,
        cooldown_memory: &'static MemoryModuleType<i32>,
        cooldown_duration: i32,
        has_item_predicate: fn(&E) -> bool,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (cooldown_memory.key(), MemoryStatus::Registered),
            ],
            timeout_duration,
            Self {
                target_position_getter,
                speed_modifier,
                item_thrower,
                cooldown_memory,
                cooldown_duration,
                has_item_predicate,
            },
        )
    }

    fn can_throw_item_to_target(&self, body: &E) -> bool {
        (self.has_item_predicate)(body) && (self.target_position_getter)(body).is_some()
    }
}

impl<E: LivingEntity> BehaviorHooks<E> for GoAndGiveItemsToTarget<E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.can_throw_item_to_target(ctx.body)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.can_throw_item_to_target(ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        if let Some(target) = (self.target_position_getter)(ctx.body) {
            BehaviorUtils::set_walk_and_look_target_memories(
                ctx.body,
                target,
                self.speed_modifier,
                CLOSE_ENOUGH_DISTANCE_TO_TARGET,
            );
        }
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(target) = (self.target_position_getter)(ctx.body) else {
            return;
        };
        let position = ctx.body.position();
        let eye_position = DVec3::new(position.x, ctx.body.get_eye_y(), position.z);
        if target.current_position().distance(eye_position)
            < f64::from(CLOSE_ENOUGH_DISTANCE_TO_TARGET)
        {
            (self.item_thrower)(ctx.world, ctx.body, target.current_position());
            ctx.brain()
                .set_memory(self.cooldown_memory, self.cooldown_duration);
        }
    }
}
