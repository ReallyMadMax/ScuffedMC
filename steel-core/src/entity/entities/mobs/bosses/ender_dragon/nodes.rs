//! Vanilla `EnderDragon.findClosestNode`/`findPath`: the dragon flies between 24 fixed
//! nodes in three rings around the End's centre.

use std::f32::consts::PI;

use steel_math::trig;
use steel_utils::BlockPos;

use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::node::{Node, NodeHeap, NodeStore};
use crate::entity::ai::path::Path;
use crate::world::LevelReader;

/// Vanilla `nodes.length`.
pub const NODE_COUNT: usize = 24;
/// Vanilla's outer ring holds nodes 0 to 11, around the pillars.
pub const OUTER_RING_NODES: usize = 12;
/// Vanilla's middle ring ends at node 19.
const MIDDLE_RING_END: usize = 20;
const OUTER_RING_RADIUS: f32 = 60.0;
const MIDDLE_RING_RADIUS: f32 = 40.0;
const INNER_RING_RADIUS: f32 = 20.0;
const OUTER_RING_STEP: f32 = PI / 12.0;
const MIDDLE_RING_STEP: f32 = PI / 8.0;
const INNER_RING_STEP: f32 = PI / 4.0;
/// Vanilla `yAdjustment`: nodes hover this far over the ground...
const BASE_Y_ADJUSTMENT: i32 = 5;
/// ...the middle ring ten blocks higher...
const MIDDLE_RING_Y_ADJUSTMENT: i32 = 10;
/// ...and none lower than this.
const MIN_NODE_Y: i32 = 73;
/// Vanilla `findClosestNode`'s starting best distance.
const MAX_CLOSEST_DISTANCE: f32 = 10_000.0;

/// Vanilla `nodeAdjacency`: bit `j` of entry `i` links node `i` to node `j`.
const NODE_ADJACENCY: [i32; NODE_COUNT] = [
    6146, 8197, 8202, 16404, 32808, 32848, 65696, 131_392, 131_712, 263_424, 526_848, 525_313,
    1_581_057, 3_166_214, 2_138_120, 6_373_424, 4_358_208, 12_910_976, 9_044_480, 9_706_496,
    15_216_640, 13_688_832, 11_763_712, 8_257_536,
];

/// The dragon's flight nodes, built on first use from the terrain under them.
pub struct DragonNodeGraph {
    store: NodeStore,
    hashes: Vec<i32>,
    open_set: NodeHeap,
}

impl Default for DragonNodeGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl DragonNodeGraph {
    /// A graph whose nodes are not placed yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            store: NodeStore::new(),
            hashes: Vec::new(),
            open_set: NodeHeap::new(),
        }
    }

    /// Whether the nodes have been placed.
    #[must_use]
    pub const fn is_built(&self) -> bool {
        !self.hashes.is_empty()
    }

    /// Vanilla `findClosestNode()`'s one-time node placement.
    pub fn build(&mut self, level: &dyn LevelReader) {
        if self.is_built() {
            return;
        }
        for index in 0..NODE_COUNT {
            let (radius, step, ring_index, y_adjustment) = if index < OUTER_RING_NODES {
                (OUTER_RING_RADIUS, OUTER_RING_STEP, index, BASE_Y_ADJUSTMENT)
            } else if index < MIDDLE_RING_END {
                (
                    MIDDLE_RING_RADIUS,
                    MIDDLE_RING_STEP,
                    index - OUTER_RING_NODES,
                    BASE_Y_ADJUSTMENT + MIDDLE_RING_Y_ADJUSTMENT,
                )
            } else {
                (
                    INNER_RING_RADIUS,
                    INNER_RING_STEP,
                    index - MIDDLE_RING_END,
                    BASE_Y_ADJUSTMENT,
                )
            };
            let angle = 2.0 * (-PI + step * ring_index as f32);
            let x = (radius * trig::cos(angle)).floor() as i32;
            let z = (radius * trig::sin(angle)).floor() as i32;
            let ground = level.height_at(HeightmapType::MotionBlockingNoLeaves, x, z);
            let y = MIN_NODE_Y.max(ground + y_adjustment);
            let node = self.store.get_node(x, y, z);
            self.hashes.push(node.hash());
        }
    }

    /// The node at `index`'s position.
    #[cfg(test)]
    #[must_use]
    pub fn node_pos(&self, index: usize) -> Option<BlockPos> {
        let node = self.store.get(*self.hashes.get(index)?)?;
        Some(BlockPos::new(node.x, node.y, node.z))
    }

    /// Vanilla `findClosestNode(x, y, z)`: the nearest node from `start_index` on.
    #[must_use]
    pub fn find_closest_node(&self, x: f64, y: f64, z: f64, start_index: usize) -> usize {
        let current = Node::new(x.floor() as i32, y.floor() as i32, z.floor() as i32);
        let mut closest_distance = MAX_CLOSEST_DISTANCE;
        let mut closest_index = 0;
        for index in start_index..NODE_COUNT {
            let Some(node) = self
                .hashes
                .get(index)
                .and_then(|&hash| self.store.get(hash))
            else {
                continue;
            };
            let distance = node.distance_to_sqr(&current);
            if distance < closest_distance {
                closest_distance = distance;
                closest_index = index;
            }
        }
        closest_index
    }

    fn index_of(&self, hash: i32) -> usize {
        self.hashes
            .iter()
            .position(|&node| node == hash)
            .unwrap_or(0)
    }

    fn distance(&self, from: i32, to: i32) -> f32 {
        match (self.store.get(from), self.store.get(to)) {
            (Some(from), Some(to)) => from.distance_to(to),
            _ => f32::MAX,
        }
    }

    /// Vanilla `findPath`: A* over the node links from `start_index` to `end_index`,
    /// skipping nodes below `minimum_index`. `final_node` is appended to the route.
    pub fn find_path(
        &mut self,
        start_index: usize,
        end_index: usize,
        final_node: Option<Node>,
        minimum_index: usize,
    ) -> Option<Path> {
        if !self.is_built() {
            return None;
        }
        for &hash in &self.hashes {
            if let Some(node) = self.store.get_mut(hash) {
                node.closed = false;
                node.f = 0.0;
                node.g = 0.0;
                node.h = 0.0;
                node.came_from = None;
                node.heap_idx = -1;
            }
        }
        let from = self.hashes[start_index];
        let to = self.hashes[end_index];
        let from_to = self.distance(from, to);
        if let Some(node) = self.store.get_mut(from) {
            node.g = 0.0;
            node.h = from_to;
            node.f = from_to;
        }
        self.open_set.clear(&mut self.store);
        let _ = self.open_set.insert(&mut self.store, from);
        let mut closest = from;

        while !self.open_set.is_empty() {
            let Some(open) = self.open_set.pop(&mut self.store) else {
                break;
            };
            if open == to {
                return self.reconstruct_path(to, final_node);
            }
            if self.distance(open, to) < self.distance(closest, to) {
                closest = open;
            }
            let open_g = {
                let Some(node) = self.store.get_mut(open) else {
                    continue;
                };
                node.closed = true;
                node.g
            };
            let links = NODE_ADJACENCY[self.index_of(open)];
            for index in minimum_index..NODE_COUNT {
                if links & (1 << index) <= 0 {
                    continue;
                }
                let adjacent = self.hashes[index];
                let step = self.distance(open, adjacent);
                let to_target = self.distance(adjacent, to);
                let Some(node) = self.store.get_mut(adjacent) else {
                    continue;
                };
                if node.closed {
                    continue;
                }
                let tentative_g = open_g + step;
                if node.in_open_set() && tentative_g >= node.g {
                    continue;
                }
                node.came_from = Some(open);
                node.g = tentative_g;
                node.h = to_target;
                let cost = node.g + node.h;
                if node.in_open_set() {
                    let _ = self.open_set.change_cost(&mut self.store, adjacent, cost);
                } else {
                    node.f = cost;
                    let _ = self.open_set.insert(&mut self.store, adjacent);
                }
            }
        }

        if closest == from {
            return None;
        }
        log::debug!("Failed to find path from {start_index} to {end_index}");
        self.reconstruct_path(closest, final_node)
    }

    /// Vanilla `reconstructPath`: the chain back from `to`, then `final_node`.
    fn reconstruct_path(&self, to: i32, final_node: Option<Node>) -> Option<Path> {
        let mut nodes = Vec::new();
        let mut current = Some(to);
        while let Some(hash) = current {
            let node = self.store.get(hash)?.clone();
            current = node.came_from;
            nodes.push(node);
        }
        nodes.reverse();
        if let Some(final_node) = final_node {
            nodes.push(final_node);
        }
        let last = nodes.last()?;
        let target = BlockPos::new(last.x, last.y, last.z);
        Some(Path::new(nodes, target, true))
    }
}

#[cfg(test)]
mod tests {
    use super::{DragonNodeGraph, NODE_COUNT, OUTER_RING_NODES};
    use crate::bootstrap::init_globals;
    use crate::entity::ai::node::Node;
    use crate::test_support::fresh_test_world;

    fn graph(key: &'static str) -> DragonNodeGraph {
        init_globals();
        let fixture = fresh_test_world(key);
        let mut graph = DragonNodeGraph::new();
        graph.build(&fixture.world);
        graph
    }

    #[test]
    fn nodes_sit_on_three_rings_no_lower_than_y_73() {
        let graph = graph("dragon_nodes_rings");
        let first = graph.node_pos(0).expect("node 0");
        assert_eq!((first.x(), first.y(), first.z()), (60, 73, 0));
        for index in 0..NODE_COUNT {
            assert!(graph.node_pos(index).expect("every node").y() >= 73);
        }
        let middle = graph.node_pos(OUTER_RING_NODES).expect("node 12");
        assert_eq!((middle.x(), middle.z()), (40, 0));
    }

    #[test]
    fn the_closest_node_to_a_point_is_found_from_the_start_index() {
        let graph = graph("dragon_nodes_closest");
        assert_eq!(graph.find_closest_node(60.0, 73.0, 0.0, 0), 0);
        assert_eq!(
            graph.find_closest_node(60.0, 73.0, 0.0, OUTER_RING_NODES),
            12
        );
    }

    #[test]
    fn paths_follow_links_and_end_at_the_final_node() {
        let mut graph = graph("dragon_nodes_path");
        let path = graph
            .find_path(0, 1, Some(Node::new(5, 80, 5)), 0)
            .expect("neighbouring nodes connect");
        let nodes = path.nodes();
        assert_eq!(nodes.first().map(|node| (node.x, node.z)), Some((60, 0)));
        assert_eq!(
            nodes.last().map(|node| (node.x, node.y, node.z)),
            Some((5, 80, 5))
        );
    }
}
