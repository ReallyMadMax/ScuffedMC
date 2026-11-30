//! Vanilla `SwimNodeEvaluator`: paths for mobs that only move through water.

use rustc_hash::FxHashMap;
use steel_math::fast_floor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_utils::{BlockPos, Direction};

use crate::behavior::BlockStateBehaviorExt as _;
use crate::entity::ai::node::{Node, NodeStore};
use crate::entity::ai::node_evaluator::NodeEvaluator;
use crate::entity::ai::path::{PathComputationType, PathType, PathfindingContext};
use crate::entity::ai::walk::{MobPathSettings, WalkNeighbors, WalkNodeCollision};

/// Vanilla `getStart` lifts the start this far above the bounding box bottom.
const START_Y_OFFSET: f64 = 0.5;
/// Extra cost of a breaching node with no fluid in it.
const OUT_OF_FLUID_MALUS: f32 = 8.0;
const HORIZONTAL_DIRECTIONS: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// Finds paths through water only, optionally breaching the surface
/// (vanilla `SwimNodeEvaluator`).
#[derive(Debug, Clone)]
pub struct SwimNodeEvaluator {
    settings: MobPathSettings,
    nodes: NodeStore,
    allow_breaching: bool,
    path_types_by_pos: FxHashMap<BlockPos, PathType>,
}

impl SwimNodeEvaluator {
    /// A swimmer that may jump out of the water only when `allow_breaching` is set.
    #[must_use]
    pub fn new(settings: MobPathSettings, allow_breaching: bool) -> Self {
        Self {
            settings,
            nodes: NodeStore::new(),
            allow_breaching,
            path_types_by_pos: FxHashMap::default(),
        }
    }

    fn find_accepted_node(
        &mut self,
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<i32> {
        let path_type = self.cached_block_type(context, x, y, z);
        if !(self.allow_breaching && path_type == PathType::Breach || path_type == PathType::Water)
        {
            return None;
        }

        let path_cost = self.settings.pathfinding_malus(path_type);
        if path_cost < 0.0 {
            return None;
        }

        let out_of_fluid = context
            .get_block_state(BlockPos::new(x, y, z))
            .get_fluid_state()
            .is_empty();
        let node = self.nodes.get_node(x, y, z);
        node.path_type = path_type;
        node.cost_malus = node.cost_malus.max(path_cost);
        if out_of_fluid {
            node.cost_malus += OUT_OF_FLUID_MALUS;
        }
        Some(node.hash())
    }

    fn cached_block_type(
        &mut self,
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> PathType {
        let pos = BlockPos::new(x, y, z);
        if let Some(path_type) = self.path_types_by_pos.get(&pos) {
            return *path_type;
        }
        let path_type = self.get_path_type_of_mob(context, x, y, z);
        self.path_types_by_pos.insert(pos, path_type);
        path_type
    }

    /// Breach where the mob's box pokes into air over swimmable ground, blocked where it
    /// leaves water, otherwise water when the top corner is swimmable.
    #[must_use]
    pub fn get_path_type_of_mob(
        &self,
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> PathType {
        let mut last = BlockPos::new(x, y, z);
        for xx in x..x + self.settings.entity_width() {
            for yy in y..y + self.settings.entity_height() {
                for zz in z..z + self.settings.entity_depth() {
                    last = BlockPos::new(xx, yy, zz);
                    let state = context.get_block_state(last);
                    let fluid = state.get_fluid_state();
                    if fluid.is_empty()
                        && context
                            .get_block_state(last.below())
                            .is_pathfindable(PathComputationType::Water)
                        && state.is_air()
                    {
                        return PathType::Breach;
                    }
                    if !fluid.fluid_id.has_tag(&FluidTag::WATER) {
                        return PathType::Blocked;
                    }
                }
            }
        }

        if context
            .get_block_state(last)
            .is_pathfindable(PathComputationType::Water)
        {
            PathType::Water
        } else {
            PathType::Blocked
        }
    }

    fn is_node_valid(&self, node: Option<i32>) -> bool {
        node.and_then(|hash| self.nodes.get(hash))
            .is_some_and(|node| !node.closed)
    }

    fn has_malus(&self, node: Option<i32>) -> bool {
        node.and_then(|hash| self.nodes.get(hash))
            .is_some_and(|node| node.cost_malus >= 0.0)
    }
}

impl NodeEvaluator for SwimNodeEvaluator {
    fn get_start(&mut self, _context: &mut PathfindingContext<'_>) -> i32 {
        let bounding_box = self.settings.bounding_box();
        self.nodes
            .get_node(
                fast_floor(bounding_box.min_x()),
                fast_floor(bounding_box.min_y() + START_Y_OFFSET),
                fast_floor(bounding_box.min_z()),
            )
            .hash()
    }

    fn get_neighbors(
        &mut self,
        context: &mut PathfindingContext<'_>,
        _collision: &mut impl WalkNodeCollision,
        pos_hash: i32,
    ) -> WalkNeighbors {
        let mut neighbors = WalkNeighbors::new();
        let Some(pos) = self.nodes.get(pos_hash).map(Node::as_block_pos) else {
            return neighbors;
        };

        let mut by_direction = [None; Direction::ALL.len()];
        for (index, direction) in Direction::ALL.into_iter().enumerate() {
            let next = pos.relative(direction);
            let node = self.find_accepted_node(context, next.x(), next.y(), next.z());
            by_direction[index] = node;
            if self.is_node_valid(node)
                && let Some(node) = node
            {
                neighbors.push(node);
            }
        }

        let node_towards = |direction: Direction| {
            Direction::ALL
                .iter()
                .position(|candidate| *candidate == direction)
                .and_then(|index| by_direction[index])
        };
        for direction in HORIZONTAL_DIRECTIONS {
            let second = direction.rotate_y_clockwise();
            if !self.has_malus(node_towards(direction)) || !self.has_malus(node_towards(second)) {
                continue;
            }
            let diagonal = pos.relative(direction).relative(second);
            let node = self.find_accepted_node(context, diagonal.x(), pos.y(), diagonal.z());
            if self.is_node_valid(node)
                && let Some(node) = node
            {
                neighbors.push(node);
            }
        }

        neighbors
    }

    fn node(&self, hash: i32) -> Option<&Node> {
        self.nodes.get(hash)
    }

    fn node_mut(&mut self, hash: i32) -> Option<&mut Node> {
        self.nodes.get_mut(hash)
    }

    fn nodes_mut(&mut self) -> &mut NodeStore {
        &mut self.nodes
    }

    fn reset_search_state(&mut self) {
        self.nodes.reset_search_state();
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::BlockPos;

    use super::SwimNodeEvaluator;
    use crate::behavior::init_behaviors;
    use crate::entity::ai::node::Node;
    use crate::entity::ai::node_evaluator::NodeEvaluator as _;
    use crate::entity::ai::path::{PathType, PathfindingContext, PathfindingMalus};
    use crate::entity::ai::pathfinder::{PathFinder, PathRequest};
    use crate::entity::ai::walk::MobPathSettings;
    use crate::test_support::TestLevel;
    use crate::world::LevelReader as _;

    const WATER_Y: i32 = 62;
    const MAX_VISITED_NODES: i32 = 400;
    const MAX_PATH_LENGTH: f32 = 16.0;

    /// Stone everywhere except a one-block water tunnel along +X at [`WATER_Y`] that
    /// turns north at `x = 4`, with open air above its first block.
    fn water_tunnel() -> TestLevel {
        init_vanilla_registry();
        init_behaviors();
        let level =
            TestLevel::default().with_default_block_state(vanilla_blocks::STONE.default_state());
        for x in 0..=4 {
            level.set_test_block(
                BlockPos::new(x, WATER_Y, 0),
                vanilla_blocks::WATER.default_state(),
            );
        }
        for z in -4..0 {
            level.set_test_block(
                BlockPos::new(4, WATER_Y, z),
                vanilla_blocks::WATER.default_state(),
            );
        }
        level.set_test_block(
            BlockPos::new(0, WATER_Y + 1, 0),
            vanilla_blocks::AIR.default_state(),
        );
        level
    }

    fn evaluator(start: BlockPos) -> SwimNodeEvaluator {
        SwimNodeEvaluator::new(
            MobPathSettings::new(1, 1, 1, start, &PathfindingMalus::new()).with_in_water(true),
            false,
        )
    }

    #[test]
    fn swimmers_follow_water_around_corners() {
        let level = water_tunnel();
        let start = BlockPos::new(0, WATER_Y, 0);
        let target = BlockPos::new(4, WATER_Y, -4);
        let mut context = PathfindingContext::new(&level, start);
        let mut collision = |_| false;

        let path = PathFinder::new(MAX_VISITED_NODES)
            .find_path(
                &mut evaluator(start),
                &mut context,
                &mut collision,
                PathRequest {
                    targets: &[target],
                    max_path_length: MAX_PATH_LENGTH,
                    reach_range: 0,
                    max_visited_nodes_multiplier: 1.0,
                },
            )
            .expect("the tunnel connects both ends");

        assert!(path.can_reach());
        assert!(
            path.nodes().iter().all(|node| !level
                .get_block_state(node.as_block_pos())
                .get_fluid_state()
                .is_empty()),
            "every node stays in water"
        );
    }

    #[test]
    fn air_over_swimmable_ground_breaches_and_walls_block() {
        let level = water_tunnel();
        let start = BlockPos::new(0, WATER_Y, 0);
        let evaluator = evaluator(start);
        let mut context = PathfindingContext::new(&level, start);

        assert_eq!(
            evaluator.get_path_type_of_mob(&mut context, 1, WATER_Y, 0),
            PathType::Water
        );
        assert_eq!(
            evaluator.get_path_type_of_mob(&mut context, 0, WATER_Y + 1, 0),
            PathType::Breach
        );
        assert_eq!(
            evaluator.get_path_type_of_mob(&mut context, 1, WATER_Y + 1, 0),
            PathType::Blocked
        );
    }

    #[test]
    fn swimmers_that_cannot_breach_do_not_leave_the_water() {
        let level = water_tunnel();
        let start = BlockPos::new(0, WATER_Y, 0);
        let mut evaluator = evaluator(start);
        let mut context = PathfindingContext::new(&level, start);
        let mut collision = |_| false;
        let start_hash = evaluator.get_start(&mut context);

        let neighbors = evaluator.get_neighbors(&mut context, &mut collision, start_hash);

        let positions: Vec<BlockPos> = neighbors
            .iter()
            .filter_map(|hash| evaluator.node(hash).map(Node::as_block_pos))
            .collect();
        assert_eq!(positions, vec![BlockPos::new(1, WATER_Y, 0)]);
    }
}
