//! Vanilla `NodeEvaluator`: what the A* search asks of a movement model.

use crate::entity::ai::node::{Node, NodeStore};
use crate::entity::ai::path::PathfindingContext;
use crate::entity::ai::walk::{WalkNeighbors, WalkNodeCollision};

/// Supplies the start node and the neighbors of each node to [`PathFinder`]
/// (vanilla `NodeEvaluator`).
///
/// [`PathFinder`]: crate::entity::ai::pathfinder::PathFinder
pub trait NodeEvaluator {
    /// The hash of the node the mob starts from (vanilla `getStart`).
    fn get_start(&mut self, context: &mut PathfindingContext<'_>) -> i32;

    /// The nodes reachable in one step from `pos_hash` (vanilla `getNeighbors`).
    fn get_neighbors(
        &mut self,
        context: &mut PathfindingContext<'_>,
        collision: &mut impl WalkNodeCollision,
        pos_hash: i32,
    ) -> WalkNeighbors;

    fn node(&self, hash: i32) -> Option<&Node>;

    fn node_mut(&mut self, hash: i32) -> Option<&mut Node>;

    fn nodes_mut(&mut self) -> &mut NodeStore;

    /// Clears per-search node state before a new search.
    fn reset_search_state(&mut self);
}
