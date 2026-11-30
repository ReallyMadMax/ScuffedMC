use steel_registry::vanilla_entities;
use steel_registry::vanilla_game_rules::FORGIVE_DEAD_PLAYERS;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory;

/// Forgets its anger once the target is dead (vanilla `StopBeingAngryIfTargetDead`).
pub struct StopBeingAngryIfTargetDead;

impl StopBeingAngryIfTargetDead {
    /// The behavior.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(&memory::ANGRY_AT),),
            |ctx: &BehaviorContext<'_, E>, (angry_at,)| {
                let dead = ctx
                    .world
                    .get_entity_by_uuid(angry_at.get())
                    .and_then(|entity| {
                        let living = entity.as_living_entity()?;
                        Some(
                            living.is_dead_or_dying()
                                && (entity.entity_type() != &vanilla_entities::PLAYER
                                    || ctx.world.get_game_rule(&FORGIVE_DEAD_PLAYERS)),
                        )
                    })
                    .unwrap_or(false);
                if dead {
                    angry_at.erase(ctx.brain());
                }
                true
            },
        )
    }
}
