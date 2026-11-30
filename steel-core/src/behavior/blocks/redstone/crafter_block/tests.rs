use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction, FrontAndTop};
use steel_registry::data_components::vanilla_components::{MAP_ID, MAP_POST_PROCESSING};
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Downcast as _};

use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::items::MapItem;
use crate::block_entity::SharedBlockEntity;
use crate::block_entity::entities::CrafterBlockEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::ItemEntity;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef};
use crate::test_support::{TestWorld, dropped_items, fresh_test_world, insert_ready_full_chunk};
use crate::world::{LevelReader as _, World};

const POS: BlockPos = BlockPos::new(8, 64, 8);
const FRONT: Direction = Direction::East;
const CENTER_SLOT: usize = 4;
const CRAFTER_SLOTS: usize = 9;
const PLANKS_PER_LOG: i32 = 4;
const HONEY_BOTTLES_PER_BLOCK: usize = 4;
/// Vanilla `CrafterBlock.MAX_CRAFTING_TICKS`.
const CRAFTING_TICKS: usize = 6;

fn crafter_state() -> BlockStateId {
    vanilla_blocks::CRAFTER
        .default_state()
        .set_value(&BlockStateProperties::ORIENTATION, FrontAndTop::EastUp)
}

fn fixture(name: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(POS, crafter_state(), UpdateFlags::UPDATE_ALL));
    fixture
}

fn crafter_entity(world: &World) -> SharedBlockEntity {
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("crafter has no block entity");
    };
    block_entity
}

fn with_crafter<R>(world: &World, f: impl FnOnce(&CrafterBlockEntity) -> R) -> R {
    let block_entity = crafter_entity(world);
    let Some(crafter) = block_entity.downcast_ref::<CrafterBlockEntity>() else {
        panic!("block entity is not a crafter");
    };
    f(crafter)
}

fn container(world: &World) -> ContainerRef {
    with_crafter(world, CrafterBlockEntity::container)
}

fn fill(world: &World, slots: &[usize], item: ItemRef) {
    let container = container(world);
    let Ok(mut guard) = ContainerLockGuard::lock_all(&[&container]) else {
        panic!("crafter container should lock");
    };
    for &slot in slots {
        guard.set_item(container.container_id(), slot, ItemStack::new(item));
    }
}

fn grid(world: &World) -> Vec<ItemStack> {
    let container = container(world);
    let Ok(guard) = ContainerLockGuard::lock_all(&[&container]) else {
        panic!("crafter container should lock");
    };
    let Some(grid) = guard.get(container.container_id()) else {
        panic!("crafter container is locked");
    };
    grid.items().to_vec()
}

fn craft(world: &Arc<World>) {
    let state = world.get_block_state(POS);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .tick(state, world, POS);
}

fn count_dropped(world: &World, item: ItemRef) -> i32 {
    dropped_items(world, POS.relative(FRONT).get_center())
        .iter()
        .filter_map(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .map(ItemEntity::get_item)
        })
        .filter(|stack| stack.is(item))
        .map(|stack| stack.count())
        .sum()
}

#[test]
fn crafting_ejects_the_result_in_front_and_consumes_ingredients() {
    let fixture = fixture("crafter_craft");
    let world = &fixture.world;
    fill(world, &[CENTER_SLOT], &vanilla_items::OAK_LOG);

    craft(world);

    assert_eq!(
        count_dropped(world, &vanilla_items::OAK_PLANKS),
        PLANKS_PER_LOG
    );
    assert!(grid(world).iter().all(ItemStack::is_empty));
    assert!(
        world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::CRAFTING)
    );
}

#[test]
fn crafting_without_a_recipe_changes_nothing() {
    let fixture = fixture("crafter_no_recipe");
    let world = &fixture.world;
    fill(world, &[CENTER_SLOT], &vanilla_items::DIRT);

    craft(world);

    assert!(grid(world)[CENTER_SLOT].is(&vanilla_items::DIRT));
    assert!(dropped_items(world, POS.relative(FRONT).get_center()).is_empty());
    assert!(
        !world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::CRAFTING)
    );
}

#[test]
fn crafting_ejects_recipe_remainders_too() {
    let fixture = fixture("crafter_remainders");
    let world = &fixture.world;
    fill(world, &[0, 1, 3, 4], &vanilla_items::HONEY_BOTTLE);

    craft(world);

    assert_eq!(count_dropped(world, &vanilla_items::HONEY_BLOCK), 1);
    assert_eq!(
        count_dropped(world, &vanilla_items::GLASS_BOTTLE),
        HONEY_BOTTLES_PER_BLOCK as i32
    );
}

#[test]
fn crafting_fills_the_container_it_faces() {
    let fixture = fixture("crafter_into_chest");
    let world = &fixture.world;
    assert!(world.set_block(
        POS.relative(FRONT),
        vanilla_blocks::BARREL.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fill(world, &[CENTER_SLOT], &vanilla_items::OAK_LOG);

    craft(world);

    assert!(dropped_items(world, POS.relative(FRONT).get_center()).is_empty());
    let Some(barrel) = world
        .get_block_entity(POS.relative(FRONT))
        .and_then(|entity| entity.container_ref())
    else {
        panic!("barrel has no container");
    };
    let Ok(guard) = ContainerLockGuard::lock_all(&[&barrel]) else {
        panic!("barrel should lock");
    };
    let Some(barrel) = guard.get(barrel.container_id()) else {
        panic!("barrel is locked");
    };
    assert!(barrel.get_item(0).is(&vanilla_items::OAK_PLANKS));
    assert_eq!(barrel.get_item(0).count(), PLANKS_PER_LOG);
}

#[test]
fn automation_fills_the_smallest_enabled_slot_first() {
    let fixture = fixture("crafter_slot_rules");
    let world = &fixture.world;
    fill(world, &[0], &vanilla_items::STONE);
    let container = container(world);
    let stone = ItemStack::new(&vanilla_items::STONE);
    let can_place = |slot| {
        let Ok(guard) = ContainerLockGuard::lock_all(&[&container]) else {
            panic!("crafter container should lock");
        };
        guard
            .get(container.container_id())
            .is_some_and(|grid| grid.can_place_item(slot, &stone))
    };

    assert!(!can_place(0), "an empty later slot takes priority");
    assert!(can_place(1));

    with_crafter(world, |crafter| crafter.set_slot_state(1, false));
    assert!(!can_place(1), "disabled slots refuse items");
    assert_eq!(with_crafter(world, CrafterBlockEntity::redstone_signal), 2);

    with_crafter(world, |crafter| crafter.set_slot_state(0, false));
    assert!(
        !with_crafter(world, |crafter| crafter.is_slot_disabled(0)),
        "occupied slots cannot be disabled"
    );

    fill(world, &[1], &vanilla_items::STONE);
    assert!(
        !with_crafter(world, |crafter| crafter.is_slot_disabled(1)),
        "setting an item re-enables the slot"
    );
}

#[test]
fn power_triggers_and_the_crafting_state_times_out() {
    let fixture = fixture("crafter_power");
    let world = &fixture.world;
    fill(world, &[CENTER_SLOT], &vanilla_items::OAK_LOG);

    assert!(world.set_block(
        POS.below(),
        vanilla_blocks::REDSTONE_BLOCK.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    assert!(
        world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::TRIGGERED)
    );
    assert!(with_crafter(world, CrafterBlockEntity::is_triggered));

    craft(world);
    let block_entity = crafter_entity(world);
    for _ in 0..CRAFTING_TICKS {
        assert!(
            world
                .get_block_state(POS)
                .get_value(&BlockStateProperties::CRAFTING)
        );
        block_entity.tick(world);
    }
    assert!(
        !world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::CRAFTING)
    );

    assert!(world.set_block(
        POS.below(),
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    assert!(
        !world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::TRIGGERED)
    );
    assert!(!with_crafter(world, CrafterBlockEntity::is_triggered));
}

#[test]
fn a_crafter_extends_maps_and_ejects_them_zoomed() {
    let fixture = fixture("crafter_map_extending");
    let world = &fixture.world;
    let map = MapItem::create(world, 0, 0, 0, true, false).expect("the world has map storage");
    let id = *map.get(MAP_ID).expect("a created map has an id");
    let paper_slots: Vec<_> = (0..CRAFTER_SLOTS)
        .filter(|&slot| slot != CENTER_SLOT)
        .collect();
    fill(world, &paper_slots, &vanilla_items::PAPER);
    let container = container(world);
    ContainerLockGuard::lock_all(&[&container])
        .expect("crafter container should lock")
        .set_item(container.container_id(), CENTER_SLOT, map);

    craft(world);

    let ejected: Vec<_> = dropped_items(world, POS.relative(FRONT).get_center())
        .iter()
        .filter_map(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .map(ItemEntity::get_item)
        })
        .collect();
    assert_eq!(ejected.len(), 1);
    let zoomed = &ejected[0];
    assert!(zoomed.is(&vanilla_items::FILLED_MAP));
    assert!(!zoomed.has(MAP_POST_PROCESSING));
    let zoomed_id = *zoomed.get(MAP_ID).expect("a map id");
    assert_ne!(zoomed_id, id);
    let data = world.get_map_data(zoomed_id).expect("the zoomed map");
    assert_eq!(data.lock().scale(), 1);
    assert!(grid(world).iter().all(ItemStack::is_empty));
}
