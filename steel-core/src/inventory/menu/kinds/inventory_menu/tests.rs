use std::sync::Arc;

use super::{InventoryKind, inventory_menu};
use crate::{
    behavior::init_behaviors,
    entity::{Entity as _, entities::ItemEntity},
    inventory::{
        click::{Click, MouseButton},
        container::Container as _,
        menu::Menu,
    },
    test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, item_stack::ItemStack, vanilla_entities, vanilla_items,
};
use steel_utils::{ChunkPos, Downcast as _, WorldAabb};

#[test]
fn partial_result_overflow_has_no_thrower() {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("inventory_menu_partial_result_overflow");
    let world = &world_fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut menu = inventory_menu(Arc::clone(&player.inventory));
    let Some(InventoryKind { handler, .. }) = menu.kind().downcast_ref::<InventoryKind>() else {
        panic!("inventory_menu should create an inventory menu");
    };
    let (crafting_container, result_id) = (handler.crafting_container(), handler.result_id());

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    menu.clicked(
        Click::Pickup {
            slot: 1,
            button: MouseButton::Left,
        },
        &player,
    );
    let result = menu
        .behavior()
        .lock_all_containers()
        .expect("container access should succeed")
        .get(result_id)
        .expect("result container is registered with the menu")
        .get_item(0)
        .clone();
    assert!(result.is(&vanilla_items::OAK_PLANKS));
    assert_eq!(result.count(), 4);

    let mut matching = result;
    matching.set_count(63);
    {
        let mut inventory = player.inventory.lock();
        for slot in 0..36 {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
        inventory.set_item(8, matching);
    }

    menu.clicked(Click::QuickMove { slot: 0 }, &player);

    assert!(crafting_container.lock().get_item(0).is_empty());
    assert!(
        menu.behavior()
            .lock_all_containers()
            .expect("container access should succeed")
            .get(result_id)
            .expect("result container is registered with the menu")
            .get_item(0)
            .is_empty()
    );
    assert_eq!(player.inventory.lock().get_item(8).count(), 64);
    let dropped = world.get_entities_in_aabb_matching(
        &WorldAabb::new(-2.0, 62.0, -2.0, 2.0, 68.0, 2.0),
        |entity| entity.entity_type() == &vanilla_entities::ITEM,
    );
    assert_eq!(dropped.len(), 1);
    let Some(item) = dropped[0].as_ref().downcast_ref::<ItemEntity>() else {
        panic!("dropped entity should retain its concrete item type");
    };
    assert!(item.get_item().is(&vanilla_items::OAK_PLANKS));
    assert_eq!(item.get_item().count(), 3);
    assert_eq!(item.get_thrower(), None);
}

// Vanilla `TransientCraftingContainer` calls `slotsChanged` from `setItem` and
// `removeItem` only, so clicks that don't change a grid slot keep the result.
#[test]
fn only_grid_item_changes_recompute_the_result() {
    /// Menu index of the first main-inventory slot.
    const FIRST_MAIN_SLOT: usize = 9;
    const SEEDED_GRID_SLOT: usize = 1;
    const EMPTY_GRID_SLOT: usize = 2;
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("inventory_menu_change_notifications");
    let player = TestPlayerBuilder::new(Arc::clone(&world_fixture.world), "Crafter", 1).build();
    let mut menu = inventory_menu(Arc::clone(&player.inventory));
    let Some(InventoryKind {
        result_container, ..
    }) = menu.kind().downcast_ref::<InventoryKind>()
    else {
        panic!("inventory_menu should create an inventory menu");
    };
    let result_container = Arc::clone(result_container);
    let click = |menu: &mut Menu, slot| {
        menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            &player,
        );
    };
    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    click(&mut menu, SEEDED_GRID_SLOT);
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::OAK_PLANKS)
    );
    // Like a stack vanilla changes in place, this tells the menu nothing.
    *result_container.lock().get_item_mut(0) = ItemStack::new(&vanilla_items::STICK);

    click(&mut menu, FIRST_MAIN_SLOT);
    click(&mut menu, EMPTY_GRID_SLOT);
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::STICK)
    );

    click(&mut menu, SEEDED_GRID_SLOT);
    assert!(menu.behavior().carried().is(&vanilla_items::OAK_LOG));
    assert!(result_container.lock().get_item(0).is_empty());
}
