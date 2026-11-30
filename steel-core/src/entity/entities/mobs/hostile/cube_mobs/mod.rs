//! Vanilla `Slime`, `MagmaCube` and `SulfurCube`, the cube mobs.

mod magma_cube;
mod slime;
mod sulfur_cube;
#[cfg(test)]
mod tests;

pub use magma_cube::MagmaCubeEntity;
pub use slime::SlimeEntity;
pub use sulfur_cube::SulfurCubeEntity;

use steel_registry::vanilla_entities;

use crate::entity::MobBase;
use crate::entity::ai::goal::{CubeMobAttackGoal, NearestAttackableTargetGoal};

/// Vanilla `NearestAttackableTargetGoal`'s default random interval.
const TARGET_INTERVAL: i32 = 10;
/// Cubes only target players at most this many blocks above or below them.
const PLAYER_TARGET_MAX_HEIGHT_DIFFERENCE: f64 = 4.0;

/// Registers the attack and targeting goals slimes and magma cubes share (their
/// `addBehaviourGoals` and `addTargetingGoals`).
fn register_enemy_goals(mob_base: &MobBase) {
    mob_base
        .goal_selector()
        .lock()
        .add_goal(2, CubeMobAttackGoal::new());
    let mut target_selector = mob_base.target_selector().lock();
    target_selector.add_goal(
        1,
        NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
            TARGET_INTERVAL,
            true,
            false,
            |target, _, cube| {
                cube.is_some_and(|cube| {
                    (target.position().y - cube.position().y).abs()
                        <= PLAYER_TARGET_MAX_HEIGHT_DIFFERENCE
                })
            },
        ),
    );
    target_selector.add_goal(
        3,
        NearestAttackableTargetGoal::new(true, |target, _| {
            target.entity_type() == &vanilla_entities::IRON_GOLEM
        }),
    );
}
