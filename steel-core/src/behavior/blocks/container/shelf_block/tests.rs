use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction, SideChainPart};
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Downcast as _};
use uuid::Uuid;

use crate::behavior::{BLOCK_BEHAVIORS, BlockHitResult, InteractionResult, InventoryAccess};
use crate::block_entity::BlockEntity;
use crate::block_entity::entities::{SHELF_SLOTS, ShelfBlockEntity};
use crate::bootstrap::init_globals;
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
use crate::world::{LevelReader as _, World};

const SHELF_POS: BlockPos = BlockPos::new(8, 64, 8);
const FACING: Direction = Direction::South;
const TEST_PLAYER_UUID: Uuid = Uuid::from_u128(1);
const TEST_PLAYER_ENTITY_ID: i32 = 1;
const STACK_COUNT: i32 = 5;
const HOTBAR_SIZE: usize = 9;
const MIDDLE_SLOT: usize = 1;
/// Horizontal fraction of the face at the center of each of the three columns.
const COLUMN_CENTERS: [f64; SHELF_SLOTS] = [1.0 / 6.0, 0.5, 5.0 / 6.0];
fn hotbar_items() -> [ItemRef; HOTBAR_SIZE] {
    [
        &vanilla_items::APPLE,
        &vanilla_items::BREAD,
        &vanilla_items::CARROT,
        &vanilla_items::STICK,
        &vanilla_items::COAL,
        &vanilla_items::FLINT,
        &vanilla_items::BONE,
        &vanilla_items::FEATHER,
        &vanilla_items::STRING,
    ]
}

fn shelf_state(powered: bool) -> BlockStateId {
    vanilla_blocks::OAK_SHELF
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, FACING)
        .set_value(&BlockStateProperties::POWERED, powered)
}

fn front_hit(pos: BlockPos, column: usize) -> BlockHitResult {
    BlockHitResult {
        location: DVec3::new(
            f64::from(pos.x()) + COLUMN_CENTERS[column],
            f64::from(pos.y()) + 0.5,
            f64::from(pos.z()) + 1.0,
        ),
        direction: FACING,
        block_pos: pos,
        miss: false,
        inside: false,
        world_border_hit: false,
    }
}

fn test_player(world: &Arc<World>) -> Arc<Player> {
    TestPlayerBuilder::new(Arc::clone(world), "ShelfTester", TEST_PLAYER_ENTITY_ID)
        .uuid(TEST_PLAYER_UUID)
        .build()
}

fn shelf_at(world: &World, pos: BlockPos) -> Arc<dyn BlockEntity> {
    let Some(block_entity) = world.get_block_entity(pos) else {
        panic!("shelf at {pos:?} has no block entity");
    };
    block_entity
}

fn shelf_item(world: &World, pos: BlockPos, slot: usize) -> ItemStack {
    let block_entity = shelf_at(world, pos);
    let Some(shelf) = block_entity.downcast_ref::<ShelfBlockEntity>() else {
        panic!("block entity at {pos:?} is not a shelf");
    };
    shelf.item(slot)
}

fn use_on(world: &Arc<World>, player: &Player, pos: BlockPos, column: usize) -> InteractionResult {
    let state = world.get_block_state(pos);
    let mut inventory =
        InventoryAccess::new(Arc::clone(&player.inventory), InteractionHand::MainHand);
    BLOCK_BEHAVIORS.get_behavior(state.get_block()).use_item_on(
        state,
        world,
        pos,
        player,
        InteractionHand::MainHand,
        &front_hit(pos, column),
        &mut inventory,
    )
}

fn chain_part(world: &World, pos: BlockPos) -> SideChainPart {
    world
        .get_block_state(pos)
        .get_value(&BlockStateProperties::SIDE_CHAIN_PART)
}

/// Three powered shelves in a row, each sitting on a redstone block.
fn powered_row(world: &Arc<World>) -> [BlockPos; SHELF_SLOTS] {
    let row = [SHELF_POS.west(), SHELF_POS, SHELF_POS.east()];
    for pos in row {
        assert!(world.set_block(
            pos.below(),
            vanilla_blocks::REDSTONE_BLOCK.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
    }
    for pos in row {
        assert!(world.set_block(pos, shelf_state(true), UpdateFlags::UPDATE_ALL));
    }
    row
}

#[test]
fn unpowered_shelf_swaps_the_held_stack_with_the_hit_slot() {
    init_globals();
    let fixture = fresh_test_world("shelf_single_swap");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(SHELF_POS));
    assert!(world.set_block(SHELF_POS, shelf_state(false), UpdateFlags::UPDATE_ALL));
    let player = test_player(world);
    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::with_count(&vanilla_items::APPLE, STACK_COUNT));

    assert_eq!(
        use_on(world, &player, SHELF_POS, MIDDLE_SLOT),
        InteractionResult::SuccessServer
    );
    let stored = shelf_item(world, SHELF_POS, MIDDLE_SLOT);
    assert!(stored.is(&vanilla_items::APPLE));
    assert_eq!(stored.count(), STACK_COUNT);
    assert!(player.inventory.lock().get_selected_item().is_empty());

    assert_eq!(
        use_on(world, &player, SHELF_POS, MIDDLE_SLOT),
        InteractionResult::SuccessServer
    );
    assert!(shelf_item(world, SHELF_POS, MIDDLE_SLOT).is_empty());
    assert_eq!(
        player.inventory.lock().get_selected_item().count(),
        STACK_COUNT
    );

    assert_eq!(
        use_on(world, &player, SHELF_POS, MIDDLE_SLOT),
        InteractionResult::SuccessServer
    );
    assert_eq!(
        use_on(world, &player, SHELF_POS, 0),
        InteractionResult::Pass,
        "an empty hand on an empty slot does nothing"
    );
}

#[test]
fn powered_shelves_chain_and_swap_the_whole_hotbar() {
    init_globals();
    let fixture = fresh_test_world("shelf_hotbar_swap");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(SHELF_POS));
    let row = powered_row(world);
    assert_eq!(
        row.map(|pos| chain_part(world, pos)),
        [
            SideChainPart::Left,
            SideChainPart::Center,
            SideChainPart::Right
        ]
    );

    let player = test_player(world);
    {
        let mut inventory = player.inventory.lock();
        for (slot, item) in hotbar_items().into_iter().enumerate() {
            inventory.set_item(slot, ItemStack::new(item));
        }
    }

    assert_eq!(
        use_on(world, &player, SHELF_POS, MIDDLE_SLOT),
        InteractionResult::SuccessServer
    );

    for (part, pos) in row.into_iter().enumerate() {
        for slot in 0..SHELF_SLOTS {
            let expected = hotbar_items()[part * SHELF_SLOTS + slot];
            assert!(
                shelf_item(world, pos, slot).is(expected),
                "shelf {part} slot {slot} should hold {}",
                expected.key
            );
        }
    }
    let inventory = player.inventory.lock();
    assert!((0..HOTBAR_SIZE).all(|slot| inventory.get_item(slot).is_empty()));
}

#[test]
fn losing_power_unlinks_the_shelf_from_its_neighbors() {
    init_globals();
    let fixture = fresh_test_world("shelf_power_loss");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(SHELF_POS));
    let row = powered_row(world);

    assert!(world.set_block(
        SHELF_POS.below(),
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL
    ));

    assert!(
        !world
            .get_block_state(SHELF_POS)
            .get_value(&BlockStateProperties::POWERED)
    );
    assert_eq!(
        row.map(|pos| chain_part(world, pos)),
        [SideChainPart::Unconnected; SHELF_SLOTS]
    );
}

#[test]
fn comparator_reads_occupied_slots_only_from_behind() {
    init_globals();
    let fixture = fresh_test_world("shelf_comparator");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(SHELF_POS));
    let state = shelf_state(false);
    assert!(world.set_block(SHELF_POS, state, UpdateFlags::UPDATE_ALL));
    let player = test_player(world);
    for slot in [0, 2] {
        player
            .inventory
            .lock()
            .set_selected_item(ItemStack::new(&vanilla_items::APPLE));
        assert_eq!(
            use_on(world, &player, SHELF_POS, slot),
            InteractionResult::SuccessServer
        );
    }
    let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());
    let state = world.get_block_state(SHELF_POS);

    assert_eq!(
        behavior.get_analog_output_signal(state, world.as_ref(), SHELF_POS, FACING.opposite()),
        0b101
    );
    assert_eq!(
        behavior.get_analog_output_signal(state, world.as_ref(), SHELF_POS, FACING),
        0
    );
}
