use std::sync::Arc;

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType};
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction};

use super::CopperChestBlock;
use crate::behavior::blocks::ChestBlock;
use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const POS: BlockPos = BlockPos::new(5, 64, 5);

fn fixture(name: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    let fixture = fresh_test_world(name);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn chest(block: BlockRef, facing: Direction, kind: ChestType) -> BlockStateId {
    block
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
        .set_value(&BlockStateProperties::CHEST_TYPE, kind)
}

fn place(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
}

#[test]
fn copper_chest_halves_combine_into_one_double_container() {
    let fixture = fixture("copper_chest_double");
    let world = &fixture.world;
    place(
        world,
        POS,
        chest(
            &vanilla_blocks::COPPER_CHEST,
            Direction::North,
            ChestType::Left,
        ),
    );
    place(
        world,
        POS.east(),
        chest(
            &vanilla_blocks::COPPER_CHEST,
            Direction::North,
            ChestType::Right,
        ),
    );

    let container =
        ChestBlock::get_container(world.get_block_state(POS), world.as_ref(), POS, false)
            .expect("copper chests are chests");

    assert_eq!(container.containers.len(), 2);
}

#[test]
fn a_copper_chest_pairs_with_any_copper_chest_and_takes_its_block() {
    let fixture = fixture("copper_chest_update_shape");
    let world = &fixture.world;
    let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::COPPER_CHEST);
    let neighbor = chest(
        &vanilla_blocks::EXPOSED_COPPER_CHEST,
        Direction::North,
        ChestType::Right,
    );

    // A single chest left of a right half turns into its left half...
    let single = chest(
        &vanilla_blocks::COPPER_CHEST,
        Direction::North,
        ChestType::Single,
    );
    let paired = behavior.update_shape(single, world, POS, Direction::East, POS.east(), neighbor);
    // ...and, as the two halves must be one block, into the neighbor's block.
    assert_eq!(
        paired,
        chest(
            &vanilla_blocks::EXPOSED_COPPER_CHEST,
            Direction::North,
            ChestType::Left
        )
    );

    // A plain chest never pairs with a copper chest.
    let plain = chest(&vanilla_blocks::CHEST, Direction::North, ChestType::Right);
    let unpaired = behavior.update_shape(single, world, POS, Direction::East, POS.east(), plain);
    assert_eq!(unpaired, single);
}

#[test]
fn a_copper_block_turns_into_the_matching_copper_chest() {
    let fixture = fixture("copper_chest_from_block");
    let world = &fixture.world;

    let state = CopperChestBlock::get_from_copper_block(
        &vanilla_blocks::WAXED_WEATHERED_COPPER,
        Direction::South,
        world.as_ref(),
        POS,
    );
    assert_eq!(
        state,
        chest(
            &vanilla_blocks::WAXED_WEATHERED_COPPER_CHEST,
            Direction::South,
            ChestType::Single
        )
    );

    let state = CopperChestBlock::get_from_copper_block(
        &vanilla_blocks::EXPOSED_COPPER,
        Direction::West,
        world.as_ref(),
        POS,
    );
    assert_eq!(
        state,
        chest(
            &vanilla_blocks::EXPOSED_COPPER_CHEST,
            Direction::West,
            ChestType::Single
        )
    );
}

#[test]
fn a_new_copper_chest_half_takes_the_least_oxidized_copper_of_the_pair() {
    let fixture = fixture("copper_chest_least_oxidized");
    let world = &fixture.world;
    // Facing north, a chest's left partner sits to its east.
    place(
        world,
        POS.east(),
        chest(
            &vanilla_blocks::WAXED_COPPER_CHEST,
            Direction::North,
            ChestType::Single,
        ),
    );

    // Oxidized copper next to a waxed unaffected chest: the pair is unwaxed unaffected.
    let state = CopperChestBlock::get_from_copper_block(
        &vanilla_blocks::OXIDIZED_COPPER,
        Direction::North,
        world.as_ref(),
        POS,
    );

    assert_eq!(
        state,
        chest(
            &vanilla_blocks::COPPER_CHEST,
            Direction::North,
            ChestType::Left
        )
    );
}

#[test]
fn copper_chests_keep_their_block_entity_only_within_their_family() {
    init_vanilla_registry();
    init_behaviors();
    let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::EXPOSED_COPPER_CHEST);
    let old = vanilla_blocks::COPPER_CHEST.default_state();
    let new = vanilla_blocks::EXPOSED_COPPER_CHEST.default_state();

    assert!(behavior.should_keep_block_entity(old, new));
    assert!(!behavior.should_keep_block_entity(vanilla_blocks::CHEST.default_state(), new));
}
