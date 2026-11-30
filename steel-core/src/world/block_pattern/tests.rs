use std::sync::Arc;

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Direction};

use super::{BlockInWorld, BlockPattern, BlockPatternBuilder};
use crate::behavior::init_behaviors;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

/// A loaded chunk around this origin.
const ORIGIN: BlockPos = BlockPos::new(8, 64, 8);

fn fixture(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_NONE));
}

fn is(block: BlockRef) -> impl Fn(&BlockInWorld<'_>) -> bool + Send + Sync + 'static {
    BlockInWorld::has_state(move |state| state.get_block() == block)
}

/// Vanilla's T-shaped iron golem pattern, with gold standing in for the pumpkin.
fn t_shape() -> BlockPattern {
    BlockPatternBuilder::start()
        .aisle(&["~^~", "###", "~#~"])
        .where_('^', is(&vanilla_blocks::GOLD_BLOCK))
        .where_('#', is(&vanilla_blocks::IRON_BLOCK))
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build()
}

/// An asymmetric "L": a top block with one block below it and one to the right of that.
fn l_shape() -> BlockPattern {
    BlockPatternBuilder::start()
        .aisle(&["^ ", "##"])
        .where_('^', is(&vanilla_blocks::GOLD_BLOCK))
        .where_('#', is(&vanilla_blocks::IRON_BLOCK))
        .build()
}

#[test]
fn right_is_forwards_cross_up() {
    // Facing north with up pointing up, "right" is east.
    let pos = BlockPattern::translate_and_rotate(ORIGIN, Direction::North, Direction::Up, 1, 0, 0);
    assert_eq!(pos, ORIGIN.east());
    // Rows go down against `up`, aisles go along `forwards`.
    let pos =
        BlockPattern::translate_and_rotate(ORIGIN, Direction::South, Direction::East, 0, 2, 3);
    assert_eq!(pos, ORIGIN.offset(-2, 0, 3));
}

#[test]
fn an_upright_pattern_is_found_from_its_top_block() {
    let fixture = fixture("block_pattern_upright");
    let world = &fixture.world;
    set(world, ORIGIN, &vanilla_blocks::GOLD_BLOCK);
    set(world, ORIGIN.below(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().west(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().east(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below_n(2), &vanilla_blocks::IRON_BLOCK);

    let pattern = t_shape();
    let found = pattern
        .find(world.as_ref(), ORIGIN)
        .expect("the T stands upright");

    assert_eq!(found.get_up(), Direction::Up);
    assert_eq!(found.get_block(1, 0, 0).pos(), ORIGIN);
    assert_eq!(found.get_block(1, 2, 0).pos(), ORIGIN.below_n(2));
    assert_eq!(
        (found.get_width(), found.get_height(), found.get_depth()),
        (3, 3, 1)
    );
}

#[test]
fn a_pattern_lying_on_its_side_is_found() {
    let fixture = fixture("block_pattern_lying");
    let world = &fixture.world;
    // The T lies flat with its head pointing north, so its "up" is north.
    set(world, ORIGIN, &vanilla_blocks::GOLD_BLOCK);
    set(world, ORIGIN.south(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.south().west(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.south().east(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.south().south(), &vanilla_blocks::IRON_BLOCK);

    let found = t_shape()
        .find(world.as_ref(), ORIGIN)
        .expect("patterns match in every orientation");

    assert_eq!(found.get_up(), Direction::North);
    assert_eq!(found.get_block(1, 2, 0).pos(), ORIGIN.south().south());
}

#[test]
fn a_flat_pattern_also_matches_its_mirror_image() {
    let fixture = fixture("block_pattern_mirror");
    let world = &fixture.world;
    // The L as written: the arm points east of the stem.
    set(world, ORIGIN, &vanilla_blocks::GOLD_BLOCK);
    set(world, ORIGIN.below(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().east(), &vanilla_blocks::IRON_BLOCK);
    assert!(l_shape().find(world.as_ref(), ORIGIN).is_some());

    // Mirrored, the arm points west; a flat pattern turned around still matches.
    set(world, ORIGIN.below().east(), &vanilla_blocks::AIR);
    set(world, ORIGIN.below().west(), &vanilla_blocks::IRON_BLOCK);
    let found = l_shape()
        .find(world.as_ref(), ORIGIN)
        .expect("the mirror image is the L seen from behind");
    assert_eq!(found.get_block(1, 1, 0).pos(), ORIGIN.below().west());
}

#[test]
fn a_broken_pattern_is_not_found() {
    let fixture = fixture("block_pattern_broken");
    let world = &fixture.world;
    set(world, ORIGIN, &vanilla_blocks::GOLD_BLOCK);
    set(world, ORIGIN.below(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().west(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().east(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below_n(2), &vanilla_blocks::IRON_BLOCK);
    // A block where the T needs air.
    set(world, ORIGIN.west(), &vanilla_blocks::STONE);

    assert!(t_shape().find(world.as_ref(), ORIGIN).is_none());
}

#[test]
fn a_match_remembers_the_states_it_saw() {
    let fixture = fixture("block_pattern_cache");
    let world = &fixture.world;
    set(world, ORIGIN, &vanilla_blocks::GOLD_BLOCK);
    set(world, ORIGIN.below(), &vanilla_blocks::IRON_BLOCK);
    set(world, ORIGIN.below().east(), &vanilla_blocks::IRON_BLOCK);
    let found = l_shape().find(world.as_ref(), ORIGIN).expect("the L");

    set(world, ORIGIN.below(), &vanilla_blocks::AIR);

    assert_eq!(
        found
            .get_block(0, 1, 0)
            .state()
            .map(|state| state.get_block()),
        Some(&vanilla_blocks::IRON_BLOCK as BlockRef),
        "vanilla reads matched blocks from the match's cache"
    );
}

#[test]
fn blocks_in_unloaded_chunks_never_match() {
    let fixture = fixture("block_pattern_unloaded");
    let world = &fixture.world;
    // Chunk (1, 0) is not loaded, so its air does not count as air.
    let edge = BlockPos::new(15, 64, 8);
    let air_column = BlockPatternBuilder::start()
        .aisle(&["~~"])
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build();

    let found = air_column.matches(world.as_ref(), edge, Direction::North, Direction::Up);
    assert!(found.is_none(), "east of x=15 is chunk (1, 0)");
    assert!(
        air_column
            .matches(world.as_ref(), edge.west(), Direction::North, Direction::Up)
            .is_some()
    );
}

#[test]
#[should_panic(expected = "missing")]
fn a_character_without_a_predicate_is_rejected() {
    let _ = BlockPatternBuilder::start().aisle(&["#"]).build();
}

#[test]
#[should_panic(expected = "width")]
fn rows_of_different_widths_are_rejected() {
    let _ = BlockPatternBuilder::start().aisle(&["##", "#"]);
}
