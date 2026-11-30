use std::sync::Arc;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, EntityTracker};
use super::{present, registered};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, WalkTarget};

/// Vanilla `SetWalkTargetFromAttackTargetIfTargetOutOfReach.PROJECTILE_ATTACK_RANGE_BUFFER`.
const PROJECTILE_ATTACK_RANGE_BUFFER: i32 = 1;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Walks towards `ATTACK_TARGET` until it is visible and within reach
/// (vanilla `SetWalkTargetFromAttackTargetIfTargetOutOfReach`).
pub struct SetWalkTargetFromAttackTargetIfTargetOutOfReach;

impl SetWalkTargetFromAttackTargetIfTargetOutOfReach {
    /// Chases at `speed_modifier`.
    pub fn create<E: Mob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        Self::create_with(move |_| speed_modifier)
    }

    /// Chases at the speed `speed_modifier` gives for the body.
    pub fn create_with<E: Mob>(
        speed_modifier: impl Fn(&E) -> f32 + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
                present(&memory::ATTACK_TARGET),
                registered(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (walk_target, look_target, attack_target, nearest_entities)| {
                let brain = ctx.brain();
                let to_attack = attack_target.get();
                let in_reach = nearest_entities
                    .try_get()
                    .is_some_and(|entities| entities.contains(ctx.body, &**to_attack.entity()))
                    && to_attack.living().is_some_and(|target| {
                        BehaviorUtils::is_within_attack_range(
                            ctx.body,
                            target,
                            PROJECTILE_ATTACK_RANGE_BUFFER,
                        )
                    });
                if in_reach {
                    walk_target.erase(brain);
                } else {
                    let target = to_attack.entity();
                    look_target.set(brain, EntityTracker::new(Arc::clone(target), true).into());
                    walk_target.set(
                        brain,
                        WalkTarget::new(
                            EntityTracker::new(Arc::clone(target), false).into(),
                            speed_modifier(ctx.body),
                            WALK_TARGET_CLOSE_ENOUGH_DIST,
                        ),
                    );
                }
                true
            },
        )
    }
}
