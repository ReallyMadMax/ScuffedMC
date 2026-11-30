//! Carrying items from copper chests to chests.

use std::sync::Arc;

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Direction, Downcast as _};

use super::{field, on_floor, spawn_golem, tick};
use crate::block_entity::BlockEntity;
use crate::block_entity::entities::ChestBlockEntity;
use crate::entity::ai::brain::memory;
use crate::entity::entities::CopperGolemEntity;
use crate::entity::{ContainerUser, LivingEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::inventory::lock::{ContainerId, ContainerLockGuard};
use crate::world::World;

const SOURCE: BlockPos = BlockPos::new(4, 64, 8);
const DESTINATION: BlockPos = BlockPos::new(12, 64, 8);
/// Ticks within which a golem fetches and delivers one load.
const DELIVERY_TICKS: usize = 3000;

fn chest(world: &Arc<World>, pos: BlockPos, block: BlockRef, kind: ChestType) {
    assert!(
        world.set_block(
            pos,
            block
                .default_state()
                .set_value(&BlockStateProperties::HORIZONTAL_FACING, Direction::South)
                .set_value(&BlockStateProperties::CHEST_TYPE, kind),
            UpdateFlags::UPDATE_ALL
        )
    );
}

fn chest_entity(world: &World, pos: BlockPos) -> Arc<dyn BlockEntity> {
    world.get_block_entity(pos).expect("a chest")
}

fn put(world: &World, pos: BlockPos, item: ItemStack) {
    let container = chest_entity(world, pos)
        .container_ref()
        .expect("an inventory");
    let mut guard = ContainerLockGuard::lock_all(&[&container]).expect("prepared");
    assert!(guard.set_item(container.container_id(), 0, item));
}

/// How many iron ingots the chest at `pos` holds.
fn iron(world: &World, pos: BlockPos) -> i32 {
    let container = chest_entity(world, pos)
        .container_ref()
        .expect("an inventory");
    let guard = ContainerLockGuard::lock_all(&[&container]).expect("prepared");
    guard.get(container.container_id()).map_or(0, |items| {
        items
            .items()
            .iter()
            .filter(|item| item.is(&vanilla_items::IRON_INGOT))
            .map(ItemStack::count)
            .sum()
    })
}

fn opened(world: &World, pos: BlockPos) -> i32 {
    ChestBlockEntity::get_open_count(world, pos)
}

fn ready_golem(world: &Arc<World>) -> Arc<CopperGolemEntity> {
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem
        .living_base()
        .brain()
        .erase_memory(&memory::TRANSPORT_ITEMS_COOLDOWN_TICKS);
    golem
}

#[test]
fn a_golem_carries_a_stack_of_sixteen_from_a_copper_chest_to_a_chest() {
    let fixture = field("copper_golem_transport");
    let world = &fixture.world;
    chest(
        world,
        SOURCE,
        &vanilla_blocks::COPPER_CHEST,
        ChestType::Single,
    );
    chest(
        world,
        DESTINATION,
        &vanilla_blocks::CHEST,
        ChestType::Single,
    );
    put(
        world,
        SOURCE,
        ItemStack::with_count(&vanilla_items::IRON_INGOT, 20),
    );
    let golem = ready_golem(world);

    let mut source_openers = 0;
    let mut destination_openers = 0;
    for _ in 0..DELIVERY_TICKS {
        tick(world, &golem);
        source_openers = source_openers.max(opened(world, SOURCE));
        destination_openers = destination_openers.max(opened(world, DESTINATION));
        if iron(world, DESTINATION) > 0 && opened(world, DESTINATION) == 0 {
            break;
        }
    }

    assert_eq!(iron(world, SOURCE), 4, "at most sixteen items are taken");
    assert_eq!(iron(world, DESTINATION), 16);
    assert_eq!(
        (source_openers, destination_openers),
        (1, 1),
        "the golem opens both chests through their openers counter"
    );
    assert_eq!((opened(world, SOURCE), opened(world, DESTINATION)), (0, 0));
    assert!(
        golem
            .living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::MainHand)
            .is_empty()
    );
}

#[test]
fn a_golem_with_an_open_double_chest_counts_as_opening_both_halves() {
    let fixture = field("copper_golem_double_chest");
    let world = &fixture.world;
    // Facing south, a left half's partner is to its west.
    chest(world, DESTINATION, &vanilla_blocks::CHEST, ChestType::Left);
    chest(
        world,
        DESTINATION.west(),
        &vanilla_blocks::CHEST,
        ChestType::Right,
    );
    let golem = spawn_golem(world, on_floor(11.5, 9.5));
    let container = ContainerId::from_arc(&Arc::new(()));
    assert!(!golem.has_container_open_for(container, DESTINATION));

    golem.set_opened_chest_pos(DESTINATION);

    assert!(golem.has_container_open_for(container, DESTINATION));
    assert!(golem.has_container_open_for(container, DESTINATION.west()));
    assert!(!golem.has_container_open_for(container, DESTINATION.east()));
}

#[test]
fn a_double_chest_closes_on_its_recheck_after_the_golem_leaves() {
    let fixture = field("copper_golem_double_chest_closes");
    let world = &fixture.world;
    chest(
        world,
        SOURCE,
        &vanilla_blocks::COPPER_CHEST,
        ChestType::Single,
    );
    chest(world, DESTINATION, &vanilla_blocks::CHEST, ChestType::Left);
    chest(
        world,
        DESTINATION.west(),
        &vanilla_blocks::CHEST,
        ChestType::Right,
    );
    put(
        world,
        SOURCE,
        ItemStack::with_count(&vanilla_items::IRON_INGOT, 3),
    );
    let golem = ready_golem(world);

    let mut delivered = false;
    for _ in 0..DELIVERY_TICKS {
        tick(world, &golem);
        if iron(world, DESTINATION) + iron(world, DESTINATION.west()) == 3 {
            delivered = true;
            break;
        }
    }

    assert!(delivered, "the golem fills the double chest");
    // Vanilla's double chest container never reports its users, so the golem leaves
    // both halves open for the scheduled recheck to close.
    let halves = [DESTINATION, DESTINATION.west()];
    assert_eq!(halves.map(|pos| opened(world, pos)), [1, 1]);
    for pos in halves {
        chest_entity(world, pos)
            .downcast_ref::<ChestBlockEntity>()
            .expect("a chest")
            .recheck_open();
    }
    assert_eq!(halves.map(|pos| opened(world, pos)), [0, 0]);
}
