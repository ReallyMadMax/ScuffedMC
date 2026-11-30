use std::sync::Arc;

use steel_utils::types::InteractionHand;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker};
use super::{absent, present, registered};
use crate::entity::Mob;
use crate::entity::ai::brain::memory;

/// Hits `ATTACK_TARGET` once it is visible and in melee range, then cools down
/// (vanilla `MeleeAttack`).
pub struct MeleeAttack;

impl MeleeAttack {
    /// Attacks while `can_attack` holds, then waits `cooldown_between_attacks` brain ticks.
    pub fn create<E: Mob>(
        can_attack: impl Fn(&E) -> bool + Send + Sync,
        cooldown_between_attacks: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                present(&memory::ATTACK_TARGET),
                absent(&memory::ATTACK_COOLING_DOWN),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (look_target, attack_target, attack_cooling_down, nearest_entities)| {
                let body = ctx.body;
                let target = attack_target.get();
                let Some(living_target) = target.living() else {
                    return false;
                };
                if !can_attack(body)
                    || Self::is_holding_usable_non_melee_weapon(body)
                    || !body.is_within_melee_attack_range(living_target)
                    || !nearest_entities.get().contains(body, &**target.entity())
                {
                    return false;
                }

                let brain = ctx.brain();
                look_target.set(
                    brain,
                    EntityTracker::new(Arc::clone(target.entity()), true).into(),
                );
                body.swing_for_attack(InteractionHand::MainHand);
                let _hurt = body.do_hurt_target(ctx.entity, ctx.world, target.entity());
                attack_cooling_down.set_with_expiry(
                    brain,
                    true,
                    i64::from(cooldown_between_attacks),
                );
                true
            },
        )
    }

    fn is_holding_usable_non_melee_weapon<E: Mob>(body: &E) -> bool {
        body.is_holding(&mut |item| body.can_use_non_melee_weapon(item))
    }
}
