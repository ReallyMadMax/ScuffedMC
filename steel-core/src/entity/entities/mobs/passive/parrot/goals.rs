//! Vanilla `Parrot.ParrotWanderGoal`: a parrot wanders by air, preferring tree tops.

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::BlockPos;

use crate::entity::PathfinderMob;
use crate::entity::ai::goal::random_pos::land_random_pos;
use crate::entity::ai::goal::{Goal, GoalControls, WaterAvoidingRandomFlyingGoal};
use crate::world::LevelReader as _;

/// Vanilla `WaterAvoidingRandomStrollGoal.PROBABILITY`: one wander in this many skips the
/// trees.
const TREE_SKIP_PROBABILITY: f32 = 0.001;
/// Vanilla `getPosition`: a parrot in water heads for land up to this far.
const WATER_ESCAPE_DISTANCE: i32 = 15;
/// Vanilla `getTreePos`: a parrot looks for a perch this far sideways...
const TREE_SEARCH_HORIZONTAL: f64 = 3.0;
/// ...and this far up or down.
const TREE_SEARCH_VERTICAL: f64 = 6.0;

/// Vanilla `Parrot.ParrotWanderGoal`.
pub(super) struct ParrotWanderGoal {
    inner: WaterAvoidingRandomFlyingGoal,
}

impl ParrotWanderGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: WaterAvoidingRandomFlyingGoal::new(speed_modifier),
        }
    }

    /// Vanilla `getPosition`: out of water to land, else usually a nearby tree top, else
    /// wherever a flier wanders.
    fn position(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let mut pos = None;
        if mob.is_in_water() {
            pos = land_random_pos(mob, WATER_ESCAPE_DISTANCE, WATER_ESCAPE_DISTANCE);
        }
        if rand::random::<f32>() >= TREE_SKIP_PROBABILITY {
            pos = Self::tree_pos(mob);
        }
        pos.or_else(|| WaterAvoidingRandomFlyingGoal::flying_position(mob))
    }

    /// Vanilla `getTreePos`: the first air block, with air above, on leaves or a log
    /// around the parrot.
    fn tree_pos(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let world = mob.level()?;
        let mob_pos = mob.block_position();
        let position = mob.position();
        let floor = |value: f64| value.floor() as i32;
        let (min_x, min_y, min_z) = (
            floor(position.x - TREE_SEARCH_HORIZONTAL),
            floor(position.y - TREE_SEARCH_VERTICAL),
            floor(position.z - TREE_SEARCH_HORIZONTAL),
        );
        let (max_x, max_y, max_z) = (
            floor(position.x + TREE_SEARCH_HORIZONTAL),
            floor(position.y + TREE_SEARCH_VERTICAL),
            floor(position.z + TREE_SEARCH_HORIZONTAL),
        );
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let pos = BlockPos::new(x, y, z);
                    if pos == mob_pos {
                        continue;
                    }
                    let below = world.get_block_state(pos.below()).get_block();
                    let can_sit_on =
                        below.has_tag(&BlockTag::LEAVES) || below.has_tag(&BlockTag::LOGS);
                    if can_sit_on
                        && world.get_block_state(pos).is_air()
                        && world.get_block_state(pos.above()).is_air()
                    {
                        return Some(pos.get_bottom_center());
                    }
                }
            }
        }
        None
    }
}

impl Goal for ParrotWanderGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use_with_position(mob, Self::position)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}
