use std::sync::Arc;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::{Entity, LivingEntity, Mob};

/// Ticks after which a mob gives up on a target it cannot reach
/// (vanilla `TIMEOUT_TO_GET_WITHIN_ATTACK_RANGE`).
const TIMEOUT_TO_GET_WITHIN_ATTACK_RANGE: i64 = 200;

/// Drops `ATTACK_TARGET` once it can no longer be attacked
/// (vanilla `StopAttackingIfTargetInvalid`).
pub struct StopAttackingIfTargetInvalid;

impl StopAttackingIfTargetInvalid {
    /// Also stops attacking once `stop_attacking_when` holds for the target.
    pub fn create<E: Mob>(
        stop_attacking_when: impl Fn(&BehaviorContext<'_, E>, &LivingEntityHandle) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        Self::create_with_callback(stop_attacking_when, |_, _| {}, true)
    }

    /// The full vanilla form: `on_target_erased` runs before the target is erased, and
    /// `can_grow_tired_of_trying_to_reach_target` drops targets unreachable for too long.
    pub fn create_with_callback<E: Mob>(
        stop_attacking_when: impl Fn(&BehaviorContext<'_, E>, &LivingEntityHandle) -> bool + Send + Sync,
        on_target_erased: impl Fn(&BehaviorContext<'_, E>, &LivingEntityHandle) + Send + Sync,
        can_grow_tired_of_trying_to_reach_target: bool,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::ATTACK_TARGET),
                registered(&memory::CANT_REACH_WALK_TARGET_SINCE),
            ),
            move |ctx: &BehaviorContext<'_, E>, (attack_target, cant_reach_since)| {
                let target = attack_target.get();
                let still_valid = target.living().is_some_and(|living_target| {
                    Mob::can_attack(ctx.body, living_target)
                        && (!can_grow_tired_of_trying_to_reach_target
                            || !Self::is_tired_of_trying_to_reach_target(
                                ctx,
                                cant_reach_since.try_get().copied(),
                            ))
                        && Entity::is_alive(living_target)
                        && Self::is_in_same_level(ctx.body, living_target)
                        && !stop_attacking_when(ctx, target)
                });
                if still_valid {
                    return true;
                }

                on_target_erased(ctx, target);
                attack_target.erase(ctx.brain());
                true
            },
        )
    }

    fn is_tired_of_trying_to_reach_target<E: LivingEntity>(
        ctx: &BehaviorContext<'_, E>,
        cant_reach_since: Option<i64>,
    ) -> bool {
        let Some(cant_reach_since) = cant_reach_since else {
            return false;
        };
        ctx.body.level().is_some_and(|world| {
            world.game_time() - cant_reach_since > TIMEOUT_TO_GET_WITHIN_ATTACK_RANGE
        })
    }

    fn is_in_same_level(body: &impl Entity, target: &dyn LivingEntity) -> bool {
        match (body.level(), target.level()) {
            (Some(body_level), Some(target_level)) => Arc::ptr_eq(&body_level, &target_level),
            _ => false,
        }
    }
}
