use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, registered};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};

/// Picks an attack target once the body may attack (vanilla `StartAttacking`).
pub struct StartAttacking;

impl StartAttacking {
    /// Sets `ATTACK_TARGET` to the target `target_finder` returns while `can_attack` holds.
    pub fn create<E: Mob>(
        can_attack: impl Fn(&BehaviorContext<'_, E>) -> bool + Send + Sync,
        target_finder: impl Fn(&BehaviorContext<'_, E>) -> Option<LivingEntityHandle> + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                absent(&memory::ATTACK_TARGET),
                registered(&memory::CANT_REACH_WALK_TARGET_SINCE),
            ),
            move |ctx: &BehaviorContext<'_, E>, (attack_target, cant_reach_since)| {
                if !can_attack(ctx) {
                    return false;
                }
                let Some(target) = target_finder(ctx) else {
                    return false;
                };
                let Some(living_target) = target.living() else {
                    return false;
                };
                if !Mob::can_attack(ctx.body, living_target) {
                    return false;
                }

                let brain = ctx.brain();
                attack_target.set(brain, target);
                cant_reach_since.erase(brain);
                true
            },
        )
    }
}
