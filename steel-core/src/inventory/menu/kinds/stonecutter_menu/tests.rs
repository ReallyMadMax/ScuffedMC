use std::sync::Arc;

use super::{StonecutterKind, recipes_for_input, stonecutter};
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
    init_vanilla_registry, item_stack::ItemStack, items::Item, stat::vanilla_stat_types,
    vanilla_blocks, vanilla_items,
};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, types::UpdateFlags};

const RESULT_SLOT: usize = 1;
/// Menu index of the first main-inventory slot (player inventory index 9).
const FIRST_MAIN_SLOT: usize = 2;
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;
const NO_SELECTION: i16 = -1;

fn test_stonecutter(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world(key);
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::STONECUTTER.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Mason", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let menu = stonecutter(Arc::clone(&player.inventory), 1, pos, world);
    (world_fixture, player, menu)
}

fn kind(menu: &Menu) -> &StonecutterKind {
    menu.kind()
        .downcast_ref::<StonecutterKind>()
        .expect("stonecutter builder should create a stonecutter menu")
}

fn insert_input(menu: &mut Menu, player: &Player, stack: ItemStack) {
    player
        .inventory
        .lock()
        .set_item(FIRST_MAIN_INVENTORY_INDEX, stack);
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT,
        },
        player,
    );
}

fn slab_button(input: &ItemStack) -> i32 {
    let index = recipes_for_input(input)
        .iter()
        .position(|recipe| {
            ItemStack::new(recipe.data().result.item()).is(&vanilla_items::STONE_SLAB)
        })
        .expect("stone can be cut into slabs");
    i32::try_from(index).expect("small recipe index")
}

fn crafted_count(player: &Player, item: &'static Item) -> i32 {
    let crafted = vanilla_stat_types::ITEM_CRAFTED.get(item);
    player
        .stats()
        .into_iter()
        .find_map(|(stat, count)| (stat == crafted).then_some(count))
        .unwrap_or(0)
}

#[test]
fn quick_moved_input_clears_selection_and_a_button_selects_its_result() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_select");
    let stone = ItemStack::with_count(&vanilla_items::STONE, 2);
    insert_input(&mut menu, &player, stone.clone());

    assert!(
        kind(&menu)
            .input_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::STONE)
    );
    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        NO_SELECTION
    );

    let button = slab_button(&stone);
    assert!(menu.click_menu_button(button, &player));

    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        button as i16
    );
    let result = kind(&menu).result_container.lock().get_item(0).clone();
    assert!(result.is(&vanilla_items::STONE_SLAB));
    assert_eq!(result.count(), 2);
}

#[test]
fn reselecting_or_out_of_range_buttons_are_rejected() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_buttons");
    let stone = ItemStack::new(&vanilla_items::STONE);
    insert_input(&mut menu, &player, stone.clone());
    let button = slab_button(&stone);
    let count = i32::try_from(recipes_for_input(&stone).len()).expect("small recipe count");

    assert!(menu.click_menu_button(button, &player));
    assert!(!menu.click_menu_button(button, &player));
    assert!(menu.click_menu_button(count, &player));
    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        button as i16
    );
}

#[test]
fn taking_the_result_consumes_one_input_and_keeps_the_selection() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_take");
    let stone = ItemStack::with_count(&vanilla_items::STONE, 2);
    insert_input(&mut menu, &player, stone.clone());
    assert!(menu.click_menu_button(slab_button(&stone), &player));

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(menu.behavior().carried().is(&vanilla_items::STONE_SLAB));
    assert_eq!(kind(&menu).input_container.lock().get_item(0).count(), 1);
    assert!(
        kind(&menu)
            .result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::STONE_SLAB)
    );
    assert_eq!(crafted_count(&player, &vanilla_items::STONE_SLAB), 2);
}

#[test]
fn using_up_the_input_clears_the_selection_and_result() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_use_up");
    let stone = ItemStack::new(&vanilla_items::STONE);
    insert_input(&mut menu, &player, stone.clone());
    assert!(menu.click_menu_button(slab_button(&stone), &player));

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(kind(&menu).input_container.lock().get_item(0).is_empty());
    assert!(kind(&menu).result_container.lock().get_item(0).is_empty());
    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        NO_SELECTION
    );
}

#[test]
fn quick_move_of_an_uncuttable_item_moves_from_main_to_hotbar() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_non_input");

    insert_input(&mut menu, &player, ItemStack::new(&vanilla_items::DIRT));

    assert!(kind(&menu).input_container.lock().get_item(0).is_empty());
    assert!(player.inventory.lock().get_item(0).is(&vanilla_items::DIRT));
}

#[test]
fn only_input_changes_rebuild_the_recipe_list() {
    /// The input slot's menu index.
    const INPUT_SLOT: usize = 0;
    let (_world, player, mut menu) = test_stonecutter("stonecutter_change_notifications");
    let stone = ItemStack::with_count(&vanilla_items::STONE, 2);
    insert_input(&mut menu, &player, stone.clone());
    let button = slab_button(&stone);
    assert!(menu.click_menu_button(button, &player));
    // Like a stack vanilla changes in place, this tells the menu nothing.
    *kind(&menu).input_container.lock().get_item_mut(0) =
        ItemStack::with_count(&vanilla_items::GRANITE, 2);

    menu.clicked(
        Click::Pickup {
            slot: FIRST_MAIN_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        button as i16
    );
    assert!(
        kind(&menu)
            .result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::STONE_SLAB)
    );

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::GRANITE);
    menu.clicked(
        Click::Pickup {
            slot: INPUT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    assert_eq!(kind(&menu).input_container.lock().get_item(0).count(), 3);
    assert_eq!(
        kind(&menu).selected_recipe.get(menu.behavior()),
        NO_SELECTION
    );
    assert!(kind(&menu).result_container.lock().get_item(0).is_empty());
}

#[test]
fn stonecutting_unlocks_the_used_recipe() {
    let (_world, player, mut menu) = test_stonecutter("stonecutter_unlocks_recipe");
    let stone = ItemStack::with_count(&vanilla_items::STONE, 2);
    insert_input(&mut menu, &player, stone.clone());
    assert!(menu.click_menu_button(slab_button(&stone), &player));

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
                "stone_slab_from_stone_stonecutting"
            ))
    );
}
