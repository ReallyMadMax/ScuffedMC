use std::sync::Arc;

use super::{SmithingKind, smithing};
use crate::{
    behavior::init_behaviors,
    entity::Entity as _,
    inventory::{
        click::{Click, MouseButton},
        container::Container as _,
        menu::Menu,
    },
    player::Player,
    test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    data_components::vanilla_components::DAMAGE, init_vanilla_registry, item_stack::ItemStack,
    items::Item, stat::vanilla_stat_types, vanilla_blocks, vanilla_items,
};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, types::UpdateFlags};

/// Menu index of the first main-inventory slot (player inventory index 9).
const FIRST_MAIN_SLOT: usize = 4;
const RESULT_SLOT: usize = 3;
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;

fn test_smithing(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world(key);
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::SMITHING_TABLE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Smith", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let menu = smithing(Arc::clone(&player.inventory), 1, pos, world);
    (world_fixture, player, menu)
}

fn give(player: &Player, offset: usize, stack: ItemStack) {
    player
        .inventory
        .lock()
        .set_item(FIRST_MAIN_INVENTORY_INDEX + offset, stack);
}

fn quick_move_main(menu: &mut Menu, player: &Player, offset: usize) {
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT + offset,
        },
        player,
    );
}

fn kind(menu: &Menu) -> &SmithingKind {
    menu.kind()
        .downcast_ref::<SmithingKind>()
        .expect("smithing builder should create a smithing menu")
}

fn crafted_count(player: &Player, item: &'static Item) -> i32 {
    let crafted = vanilla_stat_types::ITEM_CRAFTED.get(item);
    player
        .stats()
        .into_iter()
        .find_map(|(stat, count)| (stat == crafted).then_some(count))
        .unwrap_or(0)
}

fn netherite_upgrade_inputs(player: &Player, templates: i32) {
    let mut sword = ItemStack::new(&vanilla_items::DIAMOND_SWORD);
    sword.set(DAMAGE, 7);
    give(
        player,
        0,
        ItemStack::with_count(
            &vanilla_items::NETHERITE_UPGRADE_SMITHING_TEMPLATE,
            templates,
        ),
    );
    give(player, 1, sword);
    give(player, 2, ItemStack::new(&vanilla_items::NETHERITE_INGOT));
}

#[test]
fn quick_move_routes_each_input_and_builds_the_upgrade_result() {
    let (_world, player, mut menu) = test_smithing("smithing_menu_upgrade");
    netherite_upgrade_inputs(&player, 1);

    for offset in 0..3 {
        quick_move_main(&mut menu, &player, offset);
    }

    let kind = kind(&menu);
    let input = kind.input_container.lock();
    assert!(
        input
            .get_item(0)
            .is(&vanilla_items::NETHERITE_UPGRADE_SMITHING_TEMPLATE)
    );
    assert!(input.get_item(1).is(&vanilla_items::DIAMOND_SWORD));
    assert!(input.get_item(2).is(&vanilla_items::NETHERITE_INGOT));
    let result = kind.result_container.lock().get_item(0).clone();
    assert!(result.is(&vanilla_items::NETHERITE_SWORD));
    assert_eq!(result.get(DAMAGE), Some(&7));
}

#[test]
fn taking_the_result_consumes_one_of_each_input_and_awards_crafted() {
    let (_world, player, mut menu) = test_smithing("smithing_menu_take");
    netherite_upgrade_inputs(&player, 2);
    for offset in 0..3 {
        quick_move_main(&mut menu, &player, offset);
    }

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(
        menu.behavior()
            .carried()
            .is(&vanilla_items::NETHERITE_SWORD)
    );
    let kind = kind(&menu);
    let input = kind.input_container.lock();
    assert_eq!(input.get_item(0).count(), 1);
    assert!(input.get_item(1).is_empty());
    assert!(input.get_item(2).is_empty());
    assert!(kind.result_container.lock().get_item(0).is_empty());
    assert_eq!(crafted_count(&player, &vanilla_items::NETHERITE_SWORD), 1);
}

#[test]
fn quick_move_of_a_non_smithing_item_moves_from_main_to_hotbar() {
    let (_world, player, mut menu) = test_smithing("smithing_menu_non_input");
    give(&player, 0, ItemStack::new(&vanilla_items::STONE));

    quick_move_main(&mut menu, &player, 0);

    let inventory = player.inventory.lock();
    assert!(inventory.get_item(FIRST_MAIN_INVENTORY_INDEX).is_empty());
    assert!(inventory.get_item(0).is(&vanilla_items::STONE));
}

#[test]
fn filled_inputs_without_a_recipe_report_a_recipe_error() {
    let (_world, player, mut menu) = test_smithing("smithing_menu_error");
    give(
        &player,
        0,
        ItemStack::new(&vanilla_items::COAST_ARMOR_TRIM_SMITHING_TEMPLATE),
    );
    give(&player, 1, ItemStack::new(&vanilla_items::DIAMOND_SWORD));
    give(&player, 2, ItemStack::new(&vanilla_items::GOLD_INGOT));

    for offset in 0..3 {
        quick_move_main(&mut menu, &player, offset);
    }

    let kind = kind(&menu);
    assert!(
        kind.input_container
            .lock()
            .get_item(2)
            .is(&vanilla_items::GOLD_INGOT)
    );
    assert!(kind.result_container.lock().get_item(0).is_empty());
    assert_eq!(kind.has_recipe_error.get(menu.behavior()), 1);
}

#[test]
fn only_input_changes_create_the_result_again() {
    const TEMPLATE_SLOT: usize = 0;
    const BASE_SLOT: usize = 1;
    let (_world, player, mut menu) = test_smithing("smithing_menu_change_notifications");
    netherite_upgrade_inputs(&player, 1);
    for offset in 0..3 {
        quick_move_main(&mut menu, &player, offset);
    }
    let result = |menu: &Menu| kind(menu).result_container.lock().get_item(0).clone();
    let recipe_error = |menu: &Menu| kind(menu).has_recipe_error.get(menu.behavior());
    assert!(result(&menu).is(&vanilla_items::NETHERITE_SWORD));
    // Like stacks vanilla changes in place, these tell the menu nothing.
    *kind(&menu).input_container.lock().get_item_mut(BASE_SLOT) =
        ItemStack::new(&vanilla_items::DIAMOND_PICKAXE);
    *kind(&menu).result_container.lock().get_item_mut(0) = ItemStack::empty();
    let click = |menu: &mut Menu, slot, carried: ItemStack| {
        *menu.behavior_mut().carried_mut() = carried;
        menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            &player,
        );
        *menu.behavior_mut().carried_mut() = ItemStack::empty();
    };

    click(&mut menu, FIRST_MAIN_SLOT, ItemStack::empty());
    assert!(result(&menu).is_empty());
    assert_eq!(recipe_error(&menu), 0);

    // A result change only checks the recipe error.
    click(
        &mut menu,
        RESULT_SLOT,
        ItemStack::new(&vanilla_items::STONE),
    );
    assert!(result(&menu).is_empty());
    assert_eq!(recipe_error(&menu), 1);

    // The template slot refuses stone, but vanilla `Slot.setChanged` still runs.
    click(
        &mut menu,
        TEMPLATE_SLOT,
        ItemStack::new(&vanilla_items::STONE),
    );
    assert!(result(&menu).is(&vanilla_items::NETHERITE_PICKAXE));
    assert_eq!(recipe_error(&menu), 0);
}

#[test]
fn smithing_unlocks_the_used_recipe() {
    let (_world, player, mut menu) = test_smithing("smithing_unlocks_recipe");
    netherite_upgrade_inputs(&player, 1);
    for offset in 0..3 {
        quick_move_main(&mut menu, &player, offset);
    }

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(
        player
            .recipe_book
            .lock()
            .contains(&steel_utils::Identifier::vanilla_static(
                "netherite_sword_smithing"
            ))
    );
}
