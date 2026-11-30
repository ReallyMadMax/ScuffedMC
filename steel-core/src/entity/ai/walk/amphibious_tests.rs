//! Tests for the amphibious and frog flavors of [`WalkNodeEvaluator`].

use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::BlockPos;

use super::{MobPathSettings, WalkNodeEvaluator};
use crate::behavior::init_behaviors;
use crate::entity::ai::node::Node;
use crate::entity::ai::path::{PathType, PathfindingContext, PathfindingMalus};
use crate::entity::ai::pathfinder::{PathFinder, PathRequest};
use crate::test_support::TestLevel;

const SHAFT_BOTTOM: i32 = 60;
const SHAFT_TOP: i32 = 65;
const MAX_VISITED_NODES: i32 = 400;
const MAX_PATH_LENGTH: f32 = 16.0;

/// A 3x3 water shaft from [`SHAFT_BOTTOM`] to [`SHAFT_TOP`] walled with stone.
fn water_shaft() -> TestLevel {
    init_vanilla_registry();
    init_behaviors();
    let level =
        TestLevel::default().with_default_block_state(vanilla_blocks::STONE.default_state());
    for x in -1..=1 {
        for z in -1..=1 {
            for y in SHAFT_BOTTOM..=SHAFT_TOP {
                level.set_test_block(
                    BlockPos::new(x, y, z),
                    vanilla_blocks::WATER.default_state(),
                );
            }
            level.set_test_block(
                BlockPos::new(x, SHAFT_TOP + 1, z),
                vanilla_blocks::AIR.default_state(),
            );
        }
    }
    level
}

fn settings_in_water(start: BlockPos) -> MobPathSettings {
    MobPathSettings::new(1, 1, 1, start, &PathfindingMalus::new()).with_in_water(true)
}

fn path_end(
    level: &TestLevel,
    mut evaluator: WalkNodeEvaluator,
    start: BlockPos,
    target: BlockPos,
) -> Option<BlockPos> {
    let mut context = PathfindingContext::new(level, start);
    let mut collision = |_| false;
    PathFinder::new(MAX_VISITED_NODES)
        .find_path(
            &mut evaluator,
            &mut context,
            &mut collision,
            PathRequest {
                targets: &[target],
                max_path_length: MAX_PATH_LENGTH,
                reach_range: 0,
                max_visited_nodes_multiplier: 1.0,
            },
        )
        .and_then(|path| path.end_node().map(Node::as_block_pos))
}

#[test]
fn amphibious_paths_swim_straight_up_through_water() {
    let level = water_shaft();
    let start = BlockPos::new(0, SHAFT_BOTTOM, 0);
    let surface = BlockPos::new(0, SHAFT_TOP, 0);

    assert_eq!(
        path_end(
            &level,
            WalkNodeEvaluator::amphibious(settings_in_water(start), false),
            start,
            surface,
        ),
        Some(surface)
    );
    assert_ne!(
        path_end(
            &level,
            WalkNodeEvaluator::new(settings_in_water(start)),
            start,
            surface
        ),
        Some(surface),
        "walking mobs that cannot float stay at the bottom"
    );
}

#[test]
fn amphibious_water_touching_a_wall_is_a_water_border() {
    let level = water_shaft();
    let start = BlockPos::new(0, SHAFT_BOTTOM, 0);
    let evaluator = WalkNodeEvaluator::amphibious(settings_in_water(start), false);
    let mut context = PathfindingContext::new(&level, start);

    assert_eq!(
        evaluator.get_path_type_of_mob(&mut context, 0, SHAFT_BOTTOM + 2, 0),
        PathType::Water
    );
    assert_eq!(
        evaluator.get_path_type_of_mob(&mut context, 1, SHAFT_BOTTOM + 2, 0),
        PathType::WaterBorder
    );
}

#[test]
fn frogs_treat_the_space_above_lily_pads_as_open() {
    let level = water_shaft();
    let lily_pad = BlockPos::new(0, SHAFT_TOP + 1, 0);
    level.set_test_block(lily_pad, vanilla_blocks::LILY_PAD.default_state());
    let start = BlockPos::new(0, SHAFT_BOTTOM, 0);
    let above = lily_pad.above();
    let mut context = PathfindingContext::new(&level, start);

    let frog = WalkNodeEvaluator::frog(settings_in_water(start));
    let amphibious = WalkNodeEvaluator::amphibious(settings_in_water(start), true);

    assert_eq!(
        frog.get_path_type_of_mob(&mut context, above.x(), above.y(), above.z()),
        PathType::Open
    );
    assert_ne!(
        amphibious.get_path_type_of_mob(&mut context, above.x(), above.y(), above.z()),
        PathType::Open
    );
}
