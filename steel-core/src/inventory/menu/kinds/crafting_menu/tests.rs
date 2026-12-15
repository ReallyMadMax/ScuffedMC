use std::sync::Arc;

use super::{CraftingKind, crafting};
use crate::{
    behavior::init_behaviors,
    entity::{Entity as _, entities::ItemEntity},
    inventory::{
        click::{Click, MouseButton, SwapTarget},
        container::Container as _,
        menu::Menu,
    },
    player::Player,
    test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    REGISTRY, init_vanilla_registry, item_stack::ItemStack, items::Item, stat::vanilla_stat_types,
    vanilla_blocks, vanilla_entities, vanilla_game_rules, vanilla_items,
};
use steel_utils::Identifier;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

#[test]
fn partial_result_overflow_uses_the_default_drop_policy() {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("crafting_menu_partial_result_overflow");
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::CRAFTING_TABLE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut menu = crafting(Arc::clone(&player.inventory), 1, pos);
    let Some(kind) = menu.kind().downcast_ref::<CraftingKind>() else {
        panic!("crafting builder should create a crafting menu");
    };
    let (crafting_container, result_id) =
        (kind.handler.crafting_container(), kind.handler.result_id());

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

fn crafted_count(player: &Player, item: &'static Item) -> i32 {
    let crafted = vanilla_stat_types::ITEM_CRAFTED.get(item);
    player
        .stats()
        .into_iter()
        .find_map(|(stat, count)| (stat == crafted).then_some(count))
        .unwrap_or(0)
}

#[test]
fn taking_the_result_awards_item_crafted() {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("crafting_menu_item_crafted");
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::CRAFTING_TABLE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut menu = crafting(Arc::clone(&player.inventory), 1, pos);

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    menu.clicked(
        Click::Pickup {
            slot: 1,
            button: MouseButton::Left,
        },
        &player,
    );
    menu.clicked(
        Click::Pickup {
            slot: 0,
            button: MouseButton::Left,
        },
        &player,
    );
    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 4);

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    menu.clicked(
        Click::Pickup {
            slot: 1,
            button: MouseButton::Left,
        },
        &player,
    );
    menu.clicked(
        Click::Swap {
            slot: 0,
            with: SwapTarget::Hotbar(0),
        },
        &player,
    );
    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 8);

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    menu.clicked(
        Click::Pickup {
            slot: 1,
            button: MouseButton::Left,
        },
        &player,
    );
    menu.clicked(Click::QuickMove { slot: 0 }, &player);
    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 12);
}

fn crafting_fixture(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world(key);
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::CRAFTING_TABLE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let menu = crafting(Arc::clone(&player.inventory), 1, pos);
    (world_fixture, player, menu)
}

/// Places `logs` oak logs in the first grid slot and refreshes the result.
fn seed_crafting_input(menu: &mut Menu, player: &Player, logs: i32) {
    *menu.behavior_mut().carried_mut() = ItemStack::with_count(&vanilla_items::OAK_LOG, logs);
    menu.clicked(
        Click::Pickup {
            slot: 1,
            button: MouseButton::Left,
        },
        player,
    );
}

fn result_stack(menu: &Menu) -> ItemStack {
    let Some(kind) = menu.kind().downcast_ref::<CraftingKind>() else {
        panic!("crafting builder should create a crafting menu");
    };
    menu.behavior()
        .lock_all_containers()
        .expect("crafting menu containers should be accessible")
        .get(kind.handler.result_id())
        .expect("result container is registered with the menu")
        .get_item(0)
        .clone()
}

fn crafting_input_count(menu: &Menu) -> i32 {
    let Some(kind) = menu.kind().downcast_ref::<CraftingKind>() else {
        panic!("crafting builder should create a crafting menu");
    };
    kind.handler.crafting_container().lock().get_item(0).count()
}

// Vanilla's `ResultSlot` counts `min(amount, stack size)` for every removed
// portion, including the half stack taken by a secondary click.
#[test]
fn right_click_pickup_awards_vanilla_half_count() {
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_right_click");
    seed_crafting_input(&mut menu, &player, 1);

    menu.clicked(
        Click::Pickup {
            slot: 0,
            button: MouseButton::Right,
        },
        &player,
    );

    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 2);
}

// Both shift-click buttons send `QUICK_MOVE`; `Click::parse` folds button 0 and
// 1 into the same `QuickMove`, so one path covers both.
#[test]
fn shift_click_awards_the_number_of_items_moved() {
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_shift_click");
    seed_crafting_input(&mut menu, &player, 1);

    menu.clicked(Click::QuickMove { slot: 0 }, &player);

    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 4);
    assert!(result_stack(&menu).is_empty());
}

// A slot that can only accept part of the result awards and consumes a full
// recipe for the moved portion, exactly like vanilla's `onQuickCraft` path.
#[test]
fn shift_click_awards_only_the_planks_that_fit() {
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_shift_click_partial");
    seed_crafting_input(&mut menu, &player, 64);
    {
        let mut inventory = player.inventory.lock();
        for slot in 1..36 {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
        inventory.set_item(0, ItemStack::with_count(&vanilla_items::OAK_PLANKS, 63));
    }

    menu.clicked(Click::QuickMove { slot: 0 }, &player);

    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 1);
    assert_eq!(player.inventory.lock().get_item(0).count(), 64);
    assert_eq!(result_stack(&menu).count(), 4);
    assert_eq!(crafting_input_count(&menu), 63);
}

// With one free inventory slot, shift-clicking keeps crafting until that slot
// is full; the leftover result stack stays in the result slot.
#[test]
fn shift_click_crafts_until_the_inventory_is_full() {
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_shift_click_full");
    seed_crafting_input(&mut menu, &player, 64);
    {
        let mut inventory = player.inventory.lock();
        for slot in 1..36 {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
    }

    menu.clicked(Click::QuickMove { slot: 0 }, &player);

    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 64);
    assert_eq!(player.inventory.lock().get_item(0).count(), 64);
    assert_eq!(result_stack(&menu).count(), 4);
    assert_eq!(crafting_input_count(&menu), 48);
}

// Q takes one result item and Ctrl+Q takes the whole result stack; vanilla
// records each taken portion through `ResultSlot::remove`.
#[test]
fn throwing_the_result_awards_vanilla_counts() {
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_throw");
    seed_crafting_input(&mut menu, &player, 2);

    menu.clicked(
        Click::Throw {
            slot: 0,
            whole_stack: false,
        },
        &player,
    );
    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 1);

    menu.clicked(
        Click::Throw {
            slot: 0,
            whole_stack: true,
        },
        &player,
    );
    assert_eq!(crafted_count(&player, &vanilla_items::OAK_PLANKS), 5);
}

/// Replaces the result without telling the menu, like vanilla code that changes
/// the result stack in place.
fn set_result_silently(menu: &Menu, stack: ItemStack) {
    let Some(kind) = menu.kind().downcast_ref::<CraftingKind>() else {
        panic!("crafting builder should create a crafting menu");
    };
    *kind.result_container.lock().get_item_mut(0) = stack;
}

fn click(menu: &mut Menu, player: &Player, slot: usize) {
    menu.clicked(
        Click::Pickup {
            slot,
            button: MouseButton::Left,
        },
        player,
    );
}

// Vanilla `TransientCraftingContainer` calls `slotsChanged` from `setItem` and
// `removeItem` only, so clicks that don't change a grid slot keep the result.
#[test]
fn only_grid_item_changes_recompute_the_result() {
    /// Menu index of the first main-inventory slot.
    const FIRST_MAIN_SLOT: usize = 10;
    /// An empty grid slot next to the seeded one.
    const EMPTY_GRID_SLOT: usize = 2;
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_change_notifications");
    seed_crafting_input(&mut menu, &player, 1);
    set_result_silently(&menu, ItemStack::new(&vanilla_items::STICK));

    click(&mut menu, &player, FIRST_MAIN_SLOT);
    click(&mut menu, &player, EMPTY_GRID_SLOT);
    assert!(result_stack(&menu).is(&vanilla_items::STICK));

    click(&mut menu, &player, 1);
    assert!(menu.behavior().carried().is(&vanilla_items::OAK_LOG));
    assert!(result_stack(&menu).is_empty());
}

// Ctrl+Q keeps throwing while vanilla's grid change refills the result.
#[test]
fn throwing_the_whole_result_repeats_while_the_grid_refills_it() {
    const LOGS: i32 = 3;
    const PLANKS_PER_LOG: i32 = 4;
    let (_world, player, mut menu) = crafting_fixture("crafting_menu_throw_all");
    seed_crafting_input(&mut menu, &player, LOGS);

    menu.clicked(
        Click::Throw {
            slot: 0,
            whole_stack: true,
        },
        &player,
    );

    assert_eq!(
        crafted_count(&player, &vanilla_items::OAK_PLANKS),
        PLANKS_PER_LOG * LOGS
    );
    assert_eq!(crafting_input_count(&menu), 0);
    assert!(result_stack(&menu).is_empty());
}

/// [`crafting_fixture`] whose test player, which has no server, doesn't announce
/// advancements.
fn book_crafting_fixture(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    let (world, player, menu) = crafting_fixture(key);
    assert!(
        world
            .world
            .set_game_rule(&vanilla_game_rules::SHOW_ADVANCEMENT_MESSAGES, false)
    );
    (world, player, menu)
}

/// Fills the 3x3 grid's top-left 2x2 with oak planks for a crafting table.
fn place_crafting_table_inputs(menu: &mut Menu, player: &Player) {
    for slot in [1, 2, 4, 5] {
        *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_PLANKS);
        menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            player,
        );
    }
}

fn result_of(menu: &Menu) -> ItemStack {
    let Some(kind) = menu.kind().downcast_ref::<CraftingKind>() else {
        panic!("a crafting menu");
    };
    let result_id = kind.handler.result_id();
    menu.behavior()
        .lock_all_containers()
        .expect("container access should succeed")
        .get(result_id)
        .expect("result container is registered with the menu")
        .get_item(0)
        .clone()
}

fn knows(player: &Player, path: &'static str) -> bool {
    player
        .recipe_book
        .lock()
        .contains(&Identifier::vanilla_static(path))
}

#[test]
fn crafting_a_recipe_unlocks_it_and_fires_recipe_crafted() {
    let (_world, player, mut menu) = book_crafting_fixture("crafting_unlocks_recipe");
    place_crafting_table_inputs(&mut menu, &player);
    assert!(result_of(&menu).is(&vanilla_items::CRAFTING_TABLE));

    menu.clicked(
        Click::Pickup {
            slot: 0,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(menu.behavior().carried().is(&vanilla_items::CRAFTING_TABLE));
    assert!(knows(&player, "crafting_table"));
}

#[test]
fn limited_crafting_hides_results_of_unknown_recipes() {
    let (world, player, mut menu) = book_crafting_fixture("crafting_limited");
    assert!(
        world
            .world
            .set_game_rule(&vanilla_game_rules::LIMITED_CRAFTING, true)
    );

    place_crafting_table_inputs(&mut menu, &player);
    assert!(
        result_of(&menu).is_empty(),
        "an unknown recipe gives nothing"
    );

    let Some(table) = REGISTRY
        .recipes
        .by_key(&Identifier::vanilla_static("crafting_table"))
    else {
        panic!("the crafting table recipe is registered");
    };
    assert_eq!(player.award_recipes(&[table]), 1);
    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_PLANKS);
    menu.clicked(
        Click::Pickup {
            slot: 3,
            button: MouseButton::Left,
        },
        &player,
    );
    menu.clicked(
        Click::Pickup {
            slot: 3,
            button: MouseButton::Left,
        },
        &player,
    );
    assert!(
        result_of(&menu).is(&vanilla_items::CRAFTING_TABLE),
        "a known recipe crafts"
    );
}

#[test]
fn limited_crafting_still_allows_special_recipes() {
    let (world, player, mut menu) = book_crafting_fixture("crafting_limited_special");
    assert!(
        world
            .world
            .set_game_rule(&vanilla_game_rules::LIMITED_CRAFTING, true)
    );
    for slot in [1, 2] {
        let mut pick = ItemStack::new(&vanilla_items::WOODEN_PICKAXE);
        pick.set_damage_value(10);
        *menu.behavior_mut().carried_mut() = pick;
        menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            &player,
        );
    }

    assert!(
        result_of(&menu).is(&vanilla_items::WOODEN_PICKAXE),
        "repair_item is special"
    );
}

fn wand_grid() -> [ItemStack; 9] {
    let mut grid = std::array::from_fn(|_| ItemStack::empty());
    grid[0] = ItemStack::new(&vanilla_items::SNOWBALL);
    grid[4] = ItemStack::new(&vanilla_items::STICK);
    grid
}

fn seed_wand_menu(menu: &mut Menu, original: Option<ItemStack>, grid: &[ItemStack; 9]) {
    let kind = menu.kind_mut().downcast_mut::<CraftingKind>().unwrap();
    kind.editing = original;
    let table = kind.handler.crafting_container();
    for (index, stack) in grid.iter().enumerate() {
        table.lock().set_item(index, stack.clone());
    }
    set_result_silently(
        menu,
        super::wand::craft(grid).unwrap_or_else(ItemStack::empty),
    );
}

#[test]
fn closing_an_unchanged_wand_preserves_custom_data_once() {
    let (_world, player, mut menu) = crafting_fixture("wand_close_original");
    let grid = wand_grid();
    let mut original = super::wand::craft(&grid).unwrap();
    original.set(
        steel_registry::data_components::vanilla_components::CUSTOM_NAME,
        text_components::TextComponent::plain("Winter"),
    );
    seed_wand_menu(&mut menu, Some(original.clone()), &grid);
    menu.removed(&player);
    menu.removed(&player);
    let inv = player.inventory.lock();
    assert_eq!(inv.get_item(0), &original);
    assert!(inv.items()[1..].iter().all(ItemStack::is_empty));
}

#[test]
fn closing_a_valid_edit_binds_one_of_each_and_returns_surplus() {
    let (_world, player, mut menu) = crafting_fixture("wand_close_update");
    let mut grid = wand_grid();
    let original = super::wand::craft(&grid).unwrap();
    grid[3] = ItemStack::new(&vanilla_items::DARK_OAK_PLANKS);
    grid[6] = ItemStack::with_count(&vanilla_items::GUNPOWDER, 5);
    let expected = super::wand::craft(&grid).unwrap();
    seed_wand_menu(&mut menu, Some(original), &grid);
    menu.removed(&player);
    let inv = player.inventory.lock();
    assert_eq!(inv.get_item(0), &expected);
    assert_eq!(
        inv.get_item(2),
        &ItemStack::with_count(&vanilla_items::GUNPOWDER, 4)
    );
    assert_eq!(inv.items().iter().filter(|s| !s.is_empty()).count(), 2);
}

#[test]
fn closing_a_new_or_incomplete_recipe_only_returns_loose_items() {
    let (_world, player, mut menu) = crafting_fixture("wand_close_loose");
    let mut grid = wand_grid();
    seed_wand_menu(&mut menu, None, &grid);
    menu.removed(&player);
    assert!(
        player
            .inventory
            .lock()
            .get_item(0)
            .is(&vanilla_items::SNOWBALL)
    );
    assert!(
        player
            .inventory
            .lock()
            .get_item(1)
            .is(&vanilla_items::STICK)
    );
    player.inventory.lock().clear_content();
    let original = super::wand::craft(&grid).unwrap();
    grid[0] = ItemStack::empty();
    seed_wand_menu(&mut menu, Some(original), &grid);
    menu.removed(&player);
    let inv = player.inventory.lock();
    assert_eq!(inv.get_item(0), &ItemStack::new(&vanilla_items::STICK));
    assert!(inv.items()[1..].iter().all(ItemStack::is_empty));
}

#[test]
fn closing_wand_with_full_inventory_drops_one_assembled_item() {
    let (world, player, mut menu) = crafting_fixture("wand_close_full");
    let grid = wand_grid();
    let original = super::wand::craft(&grid).unwrap();
    seed_wand_menu(&mut menu, Some(original.clone()), &grid);
    for slot in 0..36 {
        player
            .inventory
            .lock()
            .set_item(slot, ItemStack::with_count(&vanilla_items::STONE, 64));
    }
    menu.removed(&player);
    let dropped = world
        .world
        .get_entities_in_aabb_matching(&WorldAabb::new(-2., 62., -2., 2., 68., 2.), |entity| {
            entity.entity_type() == &vanilla_entities::ITEM
        });
    assert_eq!(dropped.len(), 1);
    let item = dropped[0].as_ref().downcast_ref::<ItemEntity>().unwrap();
    assert_eq!(item.get_item(), original);
}
