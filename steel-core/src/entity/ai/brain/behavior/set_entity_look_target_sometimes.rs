use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};

/// Now and then looks at the closest visible entity in range
/// (vanilla `SetEntityLookTargetSometimes`).
pub struct SetEntityLookTargetSometimes;

impl SetEntityLookTargetSometimes {
    /// Looks at entities within `max_dist` blocks, waiting a uniformly chosen
    /// `interval_min..=interval_max` ticks between looks.
    pub fn create<E: LivingEntity>(
        max_dist: f32,
        interval_min: i32,
        interval_max: i32,
    ) -> impl BehaviorControl<E> {
        Self::create_matching(max_dist, interval_min, interval_max, |_| true)
    }

    /// Like [`Self::create`], only looking at entities of `entity_type`.
    pub fn create_for_type<E: LivingEntity>(
        entity_type: EntityTypeRef,
        max_dist: f32,
        interval_min: i32,
        interval_max: i32,
    ) -> impl BehaviorControl<E> {
        Self::create_matching(max_dist, interval_min, interval_max, move |entity| {
            entity.entity_type() == entity_type
        })
    }

    /// Like [`Self::create`], only looking at entities matching `predicate`.
    pub fn create_matching<E: LivingEntity>(
        max_dist: f32,
        interval_min: i32,
        interval_max: i32,
        predicate: impl Fn(&LivingEntityHandle) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        let max_dist_sqr = max_dist * max_dist;
        let mut ticker = Ticker::new(interval_min, interval_max);
        BehaviorBuilder::create(
            (
                absent(&memory::LOOK_TARGET),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>, (look_target, nearest_entities)| {
                let body = ctx.body;
                let position = body.position();
                let Some(target) = nearest_entities.get().find_closest(body, |entity| {
                    predicate(entity) && entity.distance_to_sqr(position) <= f64::from(max_dist_sqr)
                }) else {
                    return false;
                };
                if !ticker.tick_down_and_check() {
                    return false;
                }

                look_target.set(
                    ctx.brain(),
                    EntityTracker::new(Arc::clone(target.entity()), true).into(),
                );
                true
            },
        )
    }
}

/// Counts down a randomized interval between looks (vanilla `SetEntityLookTargetSometimes.Ticker`).
struct Ticker {
    interval_min: i32,
    interval_max: i32,
    ticks_until_next_start: i32,
}

impl Ticker {
    /// Vanilla rejects intervals that could restart the countdown at zero.
    const MIN_INTERVAL_FLOOR: i32 = 1;

    const fn new(interval_min: i32, interval_max: i32) -> Self {
        assert!(
            interval_min > Self::MIN_INTERVAL_FLOOR,
            "look interval must be longer than one tick"
        );
        Self {
            interval_min,
            interval_max,
            ticks_until_next_start: 0,
        }
    }

    fn tick_down_and_check(&mut self) -> bool {
        if self.ticks_until_next_start == 0 {
            self.ticks_until_next_start =
                rand::random_range(self.interval_min..=self.interval_max) - 1;
            return false;
        }

        self.ticks_until_next_start -= 1;
        self.ticks_until_next_start == 0
    }
}
