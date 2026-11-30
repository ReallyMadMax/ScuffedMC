//! Vanilla `RangedAttackMob`: a mob that `RangedAttackGoal` makes attack from range.

use crate::entity::{Mob, SharedEntity};
use crate::world::World;

/// Vanilla's default `rangedAttackUncertainty`: the spread on peaceful difficulty, and how
/// much less each difficulty level above it spreads.
const BASE_RANGED_ATTACK_UNCERTAINTY: i32 = 14;
const UNCERTAINTY_DROP_PER_DIFFICULTY: i32 = 4;

/// Vanilla `RangedAttackMob`.
pub trait RangedAttackMob: Mob {
    /// Vanilla `performRangedAttack`: attacks `target`, `entity` being this mob, with a
    /// `power` from 0.1 at point blank to 1 at the edge of the attack radius.
    fn perform_ranged_attack(&self, entity: &SharedEntity, target: &SharedEntity, power: f32);

    /// Vanilla `rangedAttackUncertainty`: how much the projectile spreads.
    fn ranged_attack_uncertainty(&self, world: &World) -> f32 {
        (BASE_RANGED_ATTACK_UNCERTAINTY
            - world.difficulty() as i32 * UNCERTAINTY_DROP_PER_DIFFICULTY) as f32
    }
}
