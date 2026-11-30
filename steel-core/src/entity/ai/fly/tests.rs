//! Tests for [`FlyNodeEvaluator`].

use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::BlockPos;

use super::FlyNodeEvaluator;
use crate::behavior::init_behaviors;
use crate::entity::ai::node::Node;
use crate::entity::ai::node_evaluator::NodeEvaluator;
use crate::entity::ai::path::{PathType, PathfindingContext, PathfindingMalus};
use crate::entity::ai::pathfinder::{PathFinder, PathRequest};
use crate::entity::ai::walk::{MobPathSettings, WalkNodeEvaluator};
use crate::test_support::TestLevel;

const FLOOR_Y: i32 = 60;
const MAX_VISITED_NODES: i32 = 800;
const MAX_PATH_LENGTH: f32 = 32.0;
/// A mob one block wide, high and deep.
const ONE_BLOCK: i32 = 1;

/// Open air over a stone floor at [`FLOOR_Y`].
fn open_sky() -> TestLevel {
    init_vanilla_registry();
    init_behaviors();
    let level = TestLevel::default().with_default_block_state(vanilla_blocks::AIR.default_state());
    for x in -8..=8 {
        for z in -8..=8 {
            level.set_test_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
            );
        }
    }
    level
}

fn settings(start: BlockPos) -> MobPathSettings {
    MobPathSettings::new(
        ONE_BLOCK,
        ONE_BLOCK,
        ONE_BLOCK,
        start,
        &PathfindingMalus::new(),
    )
}

fn path_nodes(
    level: &TestLevel,
    evaluator: &mut impl NodeEvaluator,
    start: BlockPos,
    target: BlockPos,
) -> Option<Vec<BlockPos>> {
    let mut context = PathfindingContext::new(level, start);
    let mut collision = |_| false;
    PathFinder::new(MAX_VISITED_NODES)
        .find_path(
            evaluator,
            &mut context,
            &mut collision,
            PathRequest {
                targets: &[target],
                max_path_length: MAX_PATH_LENGTH,
                reach_range: 0,
                max_visited_nodes_multiplier: 1.0,
            },
        )
        .map(|path| path.nodes().iter().map(Node::as_block_pos).collect())
}

#[test]
fn fly_paths_rise_into_open_air_that_walking_cannot_reach() {
    let level = open_sky();
    let start = BlockPos::new(0, FLOOR_Y + 1, 0);
    let target = BlockPos::new(4, FLOOR_Y + 9, 2);

    let flown = path_nodes(
        &level,
        &mut FlyNodeEvaluator::new(settings(start)),
        start,
        target,
    )
    .expect("a flying path exists");
    assert_eq!(flown.last(), Some(&target));
    assert!(
        flown.iter().any(|pos| pos.y() > FLOOR_Y + 2),
        "the path leaves the ground: {flown:?}"
    );

    let walked = path_nodes(
        &level,
        &mut WalkNodeEvaluator::new(settings(start)),
        start,
        target,
    );
    assert_ne!(
        walked.and_then(|nodes| nodes.last().copied()),
        Some(target),
        "walking mobs stay on the floor"
    );
}

#[test]
fn air_takes_the_path_type_of_the_block_below() {
    let level = open_sky();
    let start = BlockPos::new(0, FLOOR_Y + 5, 0);
    level.set_test_block(
        BlockPos::new(3, FLOOR_Y, 0),
        vanilla_blocks::LAVA.default_state(),
    );
    let mut context = PathfindingContext::new(&level, start);

    assert_eq!(
        FlyNodeEvaluator::path_type(&mut context, -3, FLOOR_Y + 1, -3),
        PathType::Walkable,
        "air on a solid floor"
    );
    assert_eq!(
        FlyNodeEvaluator::path_type(&mut context, -3, FLOOR_Y + 4, -3),
        PathType::Open,
        "air over air"
    );
    assert_eq!(
        FlyNodeEvaluator::path_type(&mut context, 3, FLOOR_Y + 1, 0),
        PathType::Fire,
        "air over lava"
    );
}

#[test]
fn edges_are_only_offered_when_both_adjacent_faces_are_passable() {
    let level = open_sky();
    let start = BlockPos::new(0, FLOOR_Y + 5, 0);
    let mut evaluator = FlyNodeEvaluator::new(settings(start));
    let mut context = PathfindingContext::new(&level, start);
    let origin = evaluator.get_start(&mut context);
    let mut collision = |_| false;

    let open: Vec<BlockPos> = evaluator
        .get_neighbors(&mut context, &mut collision, origin)
        .iter()
        .filter_map(|hash| evaluator.node(hash).map(Node::as_block_pos))
        .collect();
    assert_eq!(open.len(), 26, "every direction is free in open air");

    level.set_test_block(start.above(), vanilla_blocks::STONE.default_state());
    let mut evaluator = FlyNodeEvaluator::new(settings(start));
    let mut context = PathfindingContext::new(&level, start);
    let origin = evaluator.get_start(&mut context);
    let blocked_above: Vec<BlockPos> = evaluator
        .get_neighbors(&mut context, &mut collision, origin)
        .iter()
        .filter_map(|hash| evaluator.node(hash).map(Node::as_block_pos))
        .collect();
    assert!(!blocked_above.contains(&start.above()));
    assert!(
        blocked_above.iter().all(|pos| pos.y() <= start.y()),
        "no upward edge or corner squeezes past a blocked face: {blocked_above:?}"
    );
}
