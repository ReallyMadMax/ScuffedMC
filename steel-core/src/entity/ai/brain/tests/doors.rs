//! Closing doors behind a mob (vanilla `InteractWithDoor`).

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, DoubleBlockHalf};
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, GlobalPos};

use super::TestBrainMob;
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::behavior::InteractWithDoor;
use crate::entity::ai::brain::memory::{self, GlobalPosSet, LivingEntityHandle, MemoryKey};
use crate::entity::ai::node::Node;
use crate::entity::ai::path::Path;
use crate::entity::{LivingEntity as _, SharedEntity};
use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

/// The mob stands here, walking towards [`AHEAD`].
const HERE: BlockPos = BlockPos::new(8, 64, 8);
const BEHIND: BlockPos = BlockPos::new(8, 64, 7);
const AHEAD: BlockPos = BlockPos::new(8, 64, 9);
/// More than three blocks from the mob.
const FAR: BlockPos = BlockPos::new(8, 64, 13);

static FOLLOWER_MEMORIES: [MemoryKey; 1] = [memory::PATH.key()];
static FOLLOWER_BRAIN: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&FOLLOWER_MEMORIES, &[], Vec::new);

fn place_open_door(world: &Arc<World>, pos: BlockPos) {
    let lower = vanilla_blocks::OAK_DOOR
        .default_state()
        .set_value(&BlockStateProperties::OPEN, true);
    assert!(world.set_block(pos, lower, UpdateFlags::UPDATE_NONE));
    assert!(world.set_block(
        pos.above(),
        lower.set_value(
            &BlockStateProperties::DOUBLE_BLOCK_HALF,
            DoubleBlockHalf::Upper
        ),
        UpdateFlags::UPDATE_NONE
    ));
}

fn is_open(world: &World, pos: BlockPos) -> bool {
    world
        .get_block_state(pos)
        .get_value(&BlockStateProperties::OPEN)
}

fn doors(world: &World, positions: &[BlockPos]) -> GlobalPosSet {
    positions
        .iter()
        .map(|pos| GlobalPos::new(world.key.clone(), *pos))
        .collect()
}

#[test]
fn passed_doors_close_while_doors_on_the_path_stay_open() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world("brain_close_passed_doors");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for pos in [BEHIND, AHEAD, FAR] {
        place_open_door(world, pos);
    }
    let mob = TestBrainMob::new(
        &vanilla_entities::ZOMBIE,
        HERE.get_bottom_center(),
        Arc::downgrade(world),
    );
    let mut remembered = doors(world, &[BEHIND, AHEAD, FAR]);

    InteractWithDoor::close_doors_that_i_have_opened_or_passed_through(
        world,
        &mob,
        Some(HERE),
        Some(AHEAD),
        &mut remembered,
        None,
    );

    assert!(!is_open(world, BEHIND), "the passed door closes");
    assert!(is_open(world, AHEAD), "the door ahead stays open");
    assert!(is_open(world, FAR), "far doors are forgotten, not closed");
    assert_eq!(remembered, doors(world, &[AHEAD]));
}

#[test]
fn a_door_stays_open_for_a_mob_of_the_same_kind_walking_through() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world("brain_hold_door");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    place_open_door(world, BEHIND);
    let mob = TestBrainMob::new(
        &vanilla_entities::ZOMBIE,
        HERE.get_bottom_center(),
        Arc::downgrade(world),
    );
    let follower = Arc::new(TestBrainMob::new(
        &vanilla_entities::ZOMBIE,
        DVec3::new(8.5, 64.0, 6.5),
        Arc::downgrade(world),
    ));
    FOLLOWER_BRAIN.make_brain(follower.living_base().brain());
    let mut path = Path::new(
        vec![
            Node::new(8, 64, 6),
            Node::new(8, 64, 7),
            Node::new(8, 64, 8),
        ],
        HERE,
        true,
    );
    path.set_next_node_index(1);
    follower
        .living_base()
        .brain()
        .set_memory(&memory::PATH, path);
    let follower: SharedEntity = follower;
    let nearest = [LivingEntityHandle::new(follower).expect("a living follower")];
    let mut remembered = doors(world, &[BEHIND]);

    InteractWithDoor::close_doors_that_i_have_opened_or_passed_through(
        world,
        &mob,
        Some(HERE),
        Some(AHEAD),
        &mut remembered,
        Some(&nearest),
    );

    assert!(is_open(world, BEHIND), "the follower is walking through");
    assert!(remembered.is_empty(), "the door is forgotten all the same");
}
