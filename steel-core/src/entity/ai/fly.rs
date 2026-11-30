//! Vanilla `FlyNodeEvaluator`: paths through open air in all 26 directions.

use rustc_hash::FxHashMap;
use steel_math::fast_floor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_blocks;
use steel_utils::BlockPos;

use crate::entity::ai::node::{Node, NodeStore};
use crate::entity::ai::node_evaluator::NodeEvaluator;
use crate::entity::ai::path::{PathType, PathfindingContext};
use crate::entity::ai::walk::{
    MobPathSettings, WalkNeighbors, WalkNodeCollision, WalkNodeEvaluator, WalkPathEvaluator,
};

/// Vanilla `FlyNodeEvaluator.SMALL_MOB_SIZE`: below this average box size the start
/// node is searched for randomly.
const SMALL_MOB_SIZE: f64 = 1.0;
/// Vanilla `SMALL_MOB_INFLATED_START_NODE_BOUNDING_BOX`: small boxes are padded up to
/// this size on each axis before a start node is picked inside them.
const SMALL_MOB_INFLATED_START_NODE_BOUNDING_BOX: f64 = 1.1_f32 as f64;
/// Vanilla `MAX_START_NODE_CANDIDATES`.
const MAX_START_NODE_CANDIDATES: usize = 10;
/// Extra cost of flying over walkable ground.
const WALKABLE_EXTRA_COST: f32 = 1.0;
/// Below this cost a node is impassable.
const MIN_PASSABLE_MALUS: f32 = 0.0;

/// One neighbor of a node: its offset, and the earlier neighbors that must be
/// passable for it to be offered.
struct FlyNeighbor {
    offset: (i32, i32, i32),
    requires: &'static [usize],
}

const SOUTH: usize = 0;
const WEST: usize = 1;
const EAST: usize = 2;
const NORTH: usize = 3;
const UP: usize = 4;
const DOWN: usize = 5;
const SOUTH_UP: usize = 6;
const WEST_UP: usize = 7;
const EAST_UP: usize = 8;
const NORTH_UP: usize = 9;
const SOUTH_DOWN: usize = 10;
const WEST_DOWN: usize = 11;
const EAST_DOWN: usize = 12;
const NORTH_DOWN: usize = 13;
const NORTH_EAST: usize = 14;
const SOUTH_EAST: usize = 15;
const NORTH_WEST: usize = 16;
const SOUTH_WEST: usize = 17;

/// Vanilla `getNeighbors`, in its order: faces, then edges, then corners.
const NEIGHBORS: [FlyNeighbor; 26] = [
    FlyNeighbor {
        offset: (0, 0, 1),
        requires: &[],
    },
    FlyNeighbor {
        offset: (-1, 0, 0),
        requires: &[],
    },
    FlyNeighbor {
        offset: (1, 0, 0),
        requires: &[],
    },
    FlyNeighbor {
        offset: (0, 0, -1),
        requires: &[],
    },
    FlyNeighbor {
        offset: (0, 1, 0),
        requires: &[],
    },
    FlyNeighbor {
        offset: (0, -1, 0),
        requires: &[],
    },
    FlyNeighbor {
        offset: (0, 1, 1),
        requires: &[SOUTH, UP],
    },
    FlyNeighbor {
        offset: (-1, 1, 0),
        requires: &[WEST, UP],
    },
    FlyNeighbor {
        offset: (1, 1, 0),
        requires: &[EAST, UP],
    },
    FlyNeighbor {
        offset: (0, 1, -1),
        requires: &[NORTH, UP],
    },
    FlyNeighbor {
        offset: (0, -1, 1),
        requires: &[SOUTH, DOWN],
    },
    FlyNeighbor {
        offset: (-1, -1, 0),
        requires: &[WEST, DOWN],
    },
    FlyNeighbor {
        offset: (1, -1, 0),
        requires: &[EAST, DOWN],
    },
    FlyNeighbor {
        offset: (0, -1, -1),
        requires: &[NORTH, DOWN],
    },
    FlyNeighbor {
        offset: (1, 0, -1),
        requires: &[NORTH, EAST],
    },
    FlyNeighbor {
        offset: (1, 0, 1),
        requires: &[SOUTH, EAST],
    },
    FlyNeighbor {
        offset: (-1, 0, -1),
        requires: &[NORTH, WEST],
    },
    FlyNeighbor {
        offset: (-1, 0, 1),
        requires: &[SOUTH, WEST],
    },
    FlyNeighbor {
        offset: (1, 1, -1),
        requires: &[NORTH_EAST, NORTH, EAST, UP, NORTH_UP, EAST_UP],
    },
    FlyNeighbor {
        offset: (1, 1, 1),
        requires: &[SOUTH_EAST, SOUTH, EAST, UP, SOUTH_UP, EAST_UP],
    },
    FlyNeighbor {
        offset: (-1, 1, -1),
        requires: &[NORTH_WEST, NORTH, WEST, UP, NORTH_UP, WEST_UP],
    },
    FlyNeighbor {
        offset: (-1, 1, 1),
        requires: &[SOUTH_WEST, SOUTH, WEST, UP, SOUTH_UP, WEST_UP],
    },
    FlyNeighbor {
        offset: (1, -1, -1),
        requires: &[NORTH_EAST, NORTH, EAST, DOWN, NORTH_DOWN, EAST_DOWN],
    },
    FlyNeighbor {
        offset: (1, -1, 1),
        requires: &[SOUTH_EAST, SOUTH, EAST, DOWN, SOUTH_DOWN, EAST_DOWN],
    },
    FlyNeighbor {
        offset: (-1, -1, -1),
        requires: &[NORTH_WEST, NORTH, WEST, DOWN, NORTH_DOWN, WEST_DOWN],
    },
    FlyNeighbor {
        offset: (-1, -1, 1),
        requires: &[SOUTH_WEST, SOUTH, WEST, DOWN, SOUTH_DOWN, WEST_DOWN],
    },
];

/// Finds paths through the air for flying mobs (vanilla `FlyNodeEvaluator`).
///
/// Vanilla extends `WalkNodeEvaluator` and overrides its `getPathType`; Steel's
/// [`WalkNodeEvaluator::fly`] classifies with that override, and this evaluator runs
/// the flying search over it.
#[derive(Debug, Clone)]
pub struct FlyNodeEvaluator {
    walk: WalkNodeEvaluator,
    path_type_by_pos_cache: FxHashMap<BlockPos, PathType>,
}

impl FlyNodeEvaluator {
    /// A flying search for the mob `settings` describe.
    #[must_use]
    pub fn new(settings: MobPathSettings) -> Self {
        Self {
            walk: WalkNodeEvaluator::fly(settings),
            path_type_by_pos_cache: FxHashMap::default(),
        }
    }

    /// Vanilla `FlyNodeEvaluator.getPathType`: open air takes the danger of the block
    /// below it, and counts as walkable over anything solid.
    #[must_use]
    pub(crate) fn path_type(
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> PathType {
        let mut block_path_type = context.get_path_type_from_state(x, y, z);
        if block_path_type == PathType::Open && y > context.level().min_y() {
            let below_pos = BlockPos::new(x, y - 1, z);
            block_path_type = match context.get_path_type_from_state(x, y - 1, z) {
                PathType::Fire | PathType::Lava => PathType::Fire,
                PathType::Damaging => PathType::Damaging,
                PathType::Cocoa => PathType::Cocoa,
                PathType::Fence if below_pos != context.mob_position() => PathType::Fence,
                PathType::Fence | PathType::Walkable | PathType::Open | PathType::Water => {
                    PathType::Open
                }
                _ => PathType::Walkable,
            };
        }

        if matches!(block_path_type, PathType::Walkable | PathType::Open) {
            block_path_type =
                WalkPathEvaluator::check_neighbour_blocks(context, x, y, z, block_path_type);
        }
        block_path_type
    }

    const fn settings(&self) -> &MobPathSettings {
        self.walk.settings()
    }

    /// Vanilla `getCachedPathType`.
    fn cached_path_type(
        &mut self,
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> PathType {
        let pos = BlockPos::new(x, y, z);
        if let Some(path_type) = self.path_type_by_pos_cache.get(&pos) {
            return *path_type;
        }
        let path_type = self.walk.get_path_type_of_mob(context, x, y, z);
        self.path_type_by_pos_cache.insert(pos, path_type);
        path_type
    }

    fn can_start_at(&mut self, context: &mut PathfindingContext<'_>, pos: BlockPos) -> bool {
        let path_type = self.cached_path_type(context, pos.x(), pos.y(), pos.z());
        self.settings().pathfinding_malus(path_type) >= MIN_PASSABLE_MALUS
    }

    /// Vanilla `WalkNodeEvaluator.getStartNode`.
    fn start_node(&mut self, context: &mut PathfindingContext<'_>, pos: BlockPos) -> i32 {
        let path_type = self.cached_path_type(context, pos.x(), pos.y(), pos.z());
        let cost_malus = self.settings().pathfinding_malus(path_type);
        let node = self.walk.nodes_mut().get_node(pos.x(), pos.y(), pos.z());
        node.path_type = path_type;
        node.cost_malus = cost_malus;
        node.hash()
    }

    /// Vanilla `iteratePathfindingStartNodeCandidatePositions`: the box corners at the
    /// mob's block height, or random blocks in a padded box for small mobs.
    fn start_node_candidates(&self) -> Vec<BlockPos> {
        let bounding_box = self.settings().bounding_box();
        let block_y = f64::from(self.settings().mob_position().y());
        if bounding_box.size() >= SMALL_MOB_SIZE {
            return vec![
                BlockPos::containing(bounding_box.min_x(), block_y, bounding_box.min_z()),
                BlockPos::containing(bounding_box.min_x(), block_y, bounding_box.max_z()),
                BlockPos::containing(bounding_box.max_x(), block_y, bounding_box.min_z()),
                BlockPos::containing(bounding_box.max_x(), block_y, bounding_box.max_z()),
            ];
        }

        let padding = |size: f64| (SMALL_MOB_INFLATED_START_NODE_BOUNDING_BOX - size).max(0.0);
        let inflated = bounding_box.inflate_xyz(
            padding(bounding_box.width()),
            padding(bounding_box.height()),
            padding(bounding_box.depth()),
        );
        let min = BlockPos::new(
            fast_floor(inflated.min_x()),
            fast_floor(inflated.min_y()),
            fast_floor(inflated.min_z()),
        );
        let max = BlockPos::new(
            fast_floor(inflated.max_x()),
            fast_floor(inflated.max_y()),
            fast_floor(inflated.max_z()),
        );
        (0..MAX_START_NODE_CANDIDATES)
            .map(|_| {
                BlockPos::new(
                    rand::random_range(min.x()..=max.x()),
                    rand::random_range(min.y()..=max.y()),
                    rand::random_range(min.z()..=max.z()),
                )
            })
            .collect()
    }

    /// Vanilla `findAcceptedNode`: any passable block, a little dearer over walkable
    /// ground.
    fn find_accepted_node(
        &mut self,
        context: &mut PathfindingContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<i32> {
        let path_type = self.cached_path_type(context, x, y, z);
        let path_cost = self.settings().pathfinding_malus(path_type);
        if path_cost < MIN_PASSABLE_MALUS {
            return None;
        }

        let node = self.walk.nodes_mut().get_node(x, y, z);
        node.path_type = path_type;
        node.cost_malus = node.cost_malus.max(path_cost);
        if path_type == PathType::Walkable {
            node.cost_malus += WALKABLE_EXTRA_COST;
        }
        Some(node.hash())
    }

    fn is_open(&self, node: Option<i32>) -> bool {
        node.and_then(|hash| self.walk.node(hash))
            .is_some_and(|node| !node.closed)
    }

    fn has_malus(&self, node: Option<i32>) -> bool {
        node.and_then(|hash| self.walk.node(hash))
            .is_some_and(|node| node.cost_malus >= MIN_PASSABLE_MALUS)
    }
}

impl NodeEvaluator for FlyNodeEvaluator {
    fn get_start(&mut self, context: &mut PathfindingContext<'_>) -> i32 {
        let position = self.settings().mob_position_vec();
        let start_y = if self.settings().can_float() && self.settings().in_water() {
            let mut start_y = self.settings().mob_position().y();
            while context
                .get_block_state(BlockPos::containing(
                    position.x,
                    f64::from(start_y),
                    position.z,
                ))
                .get_block()
                == &vanilla_blocks::WATER
            {
                start_y += 1;
            }
            start_y
        } else {
            fast_floor(position.y + 0.5)
        };

        let start_pos = BlockPos::containing(position.x, f64::from(start_y), position.z);
        if !self.can_start_at(context, start_pos) {
            for candidate in self.start_node_candidates() {
                if self.can_start_at(context, candidate) {
                    return self.start_node(context, candidate);
                }
            }
        }
        self.start_node(context, start_pos)
    }

    fn get_neighbors(
        &mut self,
        context: &mut PathfindingContext<'_>,
        _collision: &mut impl WalkNodeCollision,
        pos_hash: i32,
    ) -> WalkNeighbors {
        let mut neighbors = WalkNeighbors::new();
        let Some(pos) = self.walk.node(pos_hash).map(Node::as_block_pos) else {
            return neighbors;
        };

        let mut accepted = [None; NEIGHBORS.len()];
        for (index, neighbor) in NEIGHBORS.iter().enumerate() {
            let (dx, dy, dz) = neighbor.offset;
            let node = self.find_accepted_node(context, pos.x() + dx, pos.y() + dy, pos.z() + dz);
            accepted[index] = node;
            if self.is_open(node)
                && neighbor
                    .requires
                    .iter()
                    .all(|required| self.has_malus(accepted[*required]))
                && let Some(node) = node
            {
                neighbors.push(node);
            }
        }
        neighbors
    }

    fn node(&self, hash: i32) -> Option<&Node> {
        self.walk.node(hash)
    }

    fn node_mut(&mut self, hash: i32) -> Option<&mut Node> {
        self.walk.node_mut(hash)
    }

    fn nodes_mut(&mut self) -> &mut NodeStore {
        self.walk.nodes_mut()
    }

    fn reset_search_state(&mut self) {
        self.walk.reset_search_state();
    }
}

#[cfg(test)]
mod tests;
