use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};

/// Looks at the closest visible entity in range (vanilla `SetEntityLookTarget`).
pub struct SetEntityLookTarget;

impl SetEntityLookTarget {
    /// Looks at entities of `entity_type` within `max_dist` blocks.
    pub fn create_for_type<E: LivingEntity>(
        entity_type: EntityTypeRef,
        max_dist: f32,
    ) -> impl BehaviorControl<E> {
        Self::create_matching(
            move |entity: &LivingEntityHandle| entity.entity_type() == entity_type,
            max_dist,
        )
    }

    /// Looks at entities matching `predicate` within `max_dist` blocks.
    pub fn create_matching<E: LivingEntity>(
        predicate: impl Fn(&LivingEntityHandle) -> bool + Send + Sync,
        max_dist: f32,
    ) -> impl BehaviorControl<E> {
        Self::create_matching_for_body(move |_: &E, entity| predicate(entity), max_dist)
    }

    /// Like [`Self::create_matching`], for vanilla predicates that capture the body.
    pub fn create_matching_for_body<E: LivingEntity>(
        predicate: impl Fn(&E, &LivingEntityHandle) -> bool + Send + Sync,
        max_dist: f32,
    ) -> impl BehaviorControl<E> {
        let max_dist_sqr = max_dist * max_dist;
        BehaviorBuilder::create(
            (
                absent(&memory::LOOK_TARGET),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>, (look_target, nearest_entities)| {
                let body = ctx.body;
                let position = body.position();
                let Some(target) = nearest_entities.get().find_closest(body, |entity| {
                    predicate(body, entity)
                        && entity.distance_to_sqr(position) <= f64::from(max_dist_sqr)
                        && !body.has_passenger(entity.entity().as_ref())
                }) else {
                    return false;
                };

                look_target.set(
                    ctx.brain(),
                    EntityTracker::new(Arc::clone(target.entity()), true).into(),
                );
                true
            },
        )
    }
}
