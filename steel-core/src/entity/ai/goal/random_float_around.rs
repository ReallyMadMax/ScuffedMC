//! Vanilla `Ghast.RandomFloatAroundGoal`: drifts to random spots nearby.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::{BlockPos, Direction};

use super::selector::{Goal, GoalControls};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::{Mob, PathfinderMob};
use crate::world::{LevelReader, World};

/// Vanilla `MAX_ATTEMPTS`.
const MAX_ATTEMPTS: usize = 64;
/// A new spot is picked once the wanted one is closer than this, squared.
const ARRIVED_DISTANCE_SQR: f64 = 1.0;
/// Or once the wanted one is farther than this, squared.
const TOO_FAR_DISTANCE_SQR: f64 = 3600.0;
/// Random spots lie within this many blocks of the mob on each axis.
const WANDER_RANGE: f32 = 16.0;
const SPEED_MODIFIER: f64 = 1.0;

/// Sets the move control towards a random spot within 16 blocks whenever the
/// current one is reached or far away (vanilla `Ghast.RandomFloatAroundGoal`).
pub(crate) struct RandomFloatAroundGoal {
    distance_to_blocks: i32,
}

impl RandomFloatAroundGoal {
    /// With a positive `distance_to_blocks`, spots must be air with a block within
    /// that distance along some axis.
    #[must_use]
    pub(crate) const fn new(distance_to_blocks: i32) -> Self {
        Self { distance_to_blocks }
    }

    /// Vanilla `getSuitableFlyToPosition`: a good spot within the home if one turns up,
    /// otherwise the last spot tried, kept below the terrain it floats over.
    pub(crate) fn get_suitable_fly_to_position(
        mob: &(impl Mob + ?Sized),
        world: &Arc<World>,
        distance_to_blocks: i32,
    ) -> DVec3 {
        let center = mob.position();
        let mut result = None;
        for _ in 0..MAX_ATTEMPTS {
            result = Self::choose_random_position_with_restriction(mob, center);
            if let Some(target) = result
                && Self::is_good_target(world, target, distance_to_blocks)
            {
                return target;
            }
        }

        let mut result = result.unwrap_or_else(|| Self::choose_random_position(center));
        let pos = BlockPos::containing(result.x, result.y, result.z);
        let height_y =
            LevelReader::height_at(world, HeightmapType::MotionBlocking, pos.x(), pos.z());
        if height_y < pos.y() && height_y > world.min_y() {
            let mob_y = mob.position().y;
            result.y = mob_y - (mob_y - result.y).abs();
        }
        result
    }

    fn is_good_target(world: &World, target: DVec3, distance_to_blocks: i32) -> bool {
        if distance_to_blocks <= 0 {
            return true;
        }

        let pos = BlockPos::containing(target.x, target.y, target.z);
        if !world.get_block_state(pos).is_air() {
            return false;
        }

        Direction::ALL.into_iter().any(|direction| {
            (1..distance_to_blocks).any(|distance| {
                !world
                    .get_block_state(pos.relative_n(direction, distance))
                    .is_air()
            })
        })
    }

    fn choose_random_position(center: DVec3) -> DVec3 {
        let offset = || f64::from((rand::random::<f32>() * 2.0 - 1.0) * WANDER_RANGE);
        let x = center.x + offset();
        let y = center.y + offset();
        let z = center.z + offset();
        DVec3::new(x, y, z)
    }

    fn choose_random_position_with_restriction(
        mob: &(impl Mob + ?Sized),
        center: DVec3,
    ) -> Option<DVec3> {
        let target = Self::choose_random_position(center);
        (!mob.has_home() || mob.is_within_home_vec(target)).then_some(target)
    }
}

impl Goal for RandomFloatAroundGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let move_control = mob.mob_base().controls().lock().move_control;
        if move_control.operation() != MoveControlOperation::MoveTo {
            return true;
        }

        let distance_sqr = move_control
            .wanted_position()
            .distance_squared(mob.position());
        !(ARRIVED_DISTANCE_SQR..=TOO_FAR_DISTANCE_SQR).contains(&distance_sqr)
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(world) = mob.level() else {
            return;
        };
        let result = Self::get_suitable_fly_to_position(mob, &world, self.distance_to_blocks);
        mob.mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_position(result, SPEED_MODIFIER);
    }
}
