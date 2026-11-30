use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::{Animal, Entity, PathfinderMob, SharedEntity};

const BREED_RANGE: f64 = 3.0;
const MIN_DURATION: i64 = 60;
const DURATION_SPREAD: i64 = 50;
const TIME_LIMIT: i32 = 110;
const DEFAULT_SPEED_MODIFIER: f32 = 1.0;
const DEFAULT_CLOSE_ENOUGH_DISTANCE: i32 = 2;

/// Walks to a visible partner in love and breeds once close for long enough
/// (vanilla `AnimalMakeLove`).
pub struct AnimalMakeLove {
    partner_type: EntityTypeRef,
    speed_modifier: f32,
    close_enough_distance: i32,
    spawn_child_at_time: i64,
}

impl AnimalMakeLove {
    /// Breeds with animals of `partner_type`.
    #[must_use]
    pub fn new(partner_type: EntityTypeRef) -> Behavior<Self> {
        Self::with_speed(
            partner_type,
            DEFAULT_SPEED_MODIFIER,
            DEFAULT_CLOSE_ENOUGH_DISTANCE,
        )
    }

    /// Breeds with animals of `partner_type`, walking at `speed_modifier` until within
    /// `close_enough_distance` blocks.
    #[must_use]
    pub fn with_speed(
        partner_type: EntityTypeRef,
        speed_modifier: f32,
        close_enough_distance: i32,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (
                    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
                    MemoryStatus::ValuePresent,
                ),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
            ],
            TIME_LIMIT,
            Self {
                partner_type,
                speed_modifier,
                close_enough_distance,
                spawn_child_at_time: 0,
            },
        )
    }

    fn find_valid_breed_partner<E: Animal + PathfinderMob>(
        &self,
        body: &E,
    ) -> Option<LivingEntityHandle> {
        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)?
            .find_closest(body, |entity| {
                entity.entity_type() == self.partner_type
                    && entity
                        .as_animal()
                        .is_some_and(|animal| body.can_mate(animal))
                    && !Self::is_panicking(entity.entity())
            })
    }

    fn is_panicking(entity: &SharedEntity) -> bool {
        entity
            .as_pathfinder_mob()
            .is_some_and(PathfinderMob::is_panicking)
    }

    fn breed_target<E: Animal>(&self, body: &E) -> Option<LivingEntityHandle> {
        body.living_base()
            .brain()
            .get_memory(&memory::BREED_TARGET)
            .filter(|target| target.entity_type() == self.partner_type)
    }
}

impl<E: Animal + PathfinderMob> BehaviorHooks<E> for AnimalMakeLove {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.body.is_in_love() && self.find_valid_breed_partner(ctx.body).is_some()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(partner) = self.find_valid_breed_partner(ctx.body) else {
            return;
        };
        let Some(body_handle) = LivingEntityHandle::new(Arc::clone(ctx.entity)) else {
            return;
        };
        ctx.brain()
            .set_memory(&memory::BREED_TARGET, partner.clone());
        if let Some(partner_living) = partner.living() {
            partner_living
                .living_base()
                .brain()
                .set_memory(&memory::BREED_TARGET, body_handle);
        }
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            partner.entity(),
            self.speed_modifier,
            self.close_enough_distance,
        );
        let duration = MIN_DURATION + rand::random_range(0..DURATION_SPREAD);
        self.spawn_child_at_time = ctx.game_time + duration;
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let Some(partner) = self.breed_target(ctx.body) else {
            return false;
        };
        let Some(partner_animal) = partner.as_animal() else {
            return false;
        };
        Entity::is_alive(&**partner.entity())
            && ctx.body.can_mate(partner_animal)
            && BehaviorUtils::entity_is_visible(ctx.body, partner.entity().as_ref())
            && ctx.game_time <= self.spawn_child_at_time
            && !ctx.body.is_panicking()
            && !Self::is_panicking(partner.entity())
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(partner) = self.breed_target(ctx.body) else {
            return;
        };
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            partner.entity(),
            self.speed_modifier,
            self.close_enough_distance,
        );
        if partner.distance_to_sqr(ctx.body.position()) >= BREED_RANGE * BREED_RANGE
            || ctx.game_time < self.spawn_child_at_time
        {
            return;
        }
        let Some(partner_animal) = partner.as_animal() else {
            return;
        };

        ctx.body
            .spawn_child_from_breeding(ctx.world, partner_animal);
        ctx.brain().erase_memory(&memory::BREED_TARGET);
        partner_animal
            .living_base()
            .brain()
            .erase_memory(&memory::BREED_TARGET);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        brain.erase_memory(&memory::BREED_TARGET);
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::LOOK_TARGET);
        self.spawn_child_at_time = 0;
    }
}
