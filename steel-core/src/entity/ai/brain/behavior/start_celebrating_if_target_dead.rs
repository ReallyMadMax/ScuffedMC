use steel_registry::vanilla_entities;
use steel_registry::vanilla_game_rules::FORGIVE_DEAD_PLAYERS;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, present, registered};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory;

/// Celebrates where its target died (vanilla `StartCelebratingIfTargetDead`).
pub struct StartCelebratingIfTargetDead;

impl StartCelebratingIfTargetDead {
    /// Celebrates for `celebrate_duration` ticks, dancing when `dance` holds.
    pub fn create<E: LivingEntity>(
        celebrate_duration: i64,
        dance: impl Fn(&E, &dyn LivingEntity) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::ATTACK_TARGET),
                registered(&memory::ANGRY_AT),
                absent(&memory::CELEBRATE_LOCATION),
                registered(&memory::DANCING),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (attack_target, angry_at, celebrate_at, dancing)| {
                let target = attack_target.get();
                let Some(living) = target.living() else {
                    return false;
                };
                if !living.is_dead_or_dying() {
                    return false;
                }
                let brain = ctx.brain();
                if dance(ctx.body, living) {
                    dancing.set_with_expiry(brain, true, celebrate_duration);
                }
                celebrate_at.set_with_expiry(brain, living.block_position(), celebrate_duration);
                if living.entity_type() != &vanilla_entities::PLAYER
                    || ctx.world.get_game_rule(&FORGIVE_DEAD_PLAYERS)
                {
                    attack_target.erase(brain);
                    angry_at.erase(brain);
                }
                true
            },
        )
    }
}
