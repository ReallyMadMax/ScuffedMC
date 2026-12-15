use std::sync::Arc;

use steel_protocol::packets::game::SPlaceRecipe;
use steel_registry::item_stack::ItemStack;
use steel_registry::packets::play::C_PLACE_GHOST_RECIPE;
use steel_registry::recipe::UntypedRecipeRef;
use steel_registry::recipe::display::RecipeDisplayId;
use steel_registry::{REGISTRY, vanilla_items};
use steel_utils::Identifier;
use steel_utils::locks::IntoShared as _;
use steel_utils::types::GameType;

use super::PostPlaceAction;
use crate::block_entity::entities::FurnaceKind;
use crate::bootstrap::init_globals;
use crate::inventory::container::{Container as _, SimpleContainer};
use crate::inventory::lock::ContainerRef;
use crate::inventory::menu::Menu;
use crate::inventory::menu::kinds::{furnace_menu, inventory_menu};
use crate::player::Player;
use crate::test_support::command::{TestConnectionHandles, packet_id, test_connection};
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

/// The 2x2 grid's menu slots in the inventory menu.
const INVENTORY_GRID: [usize; 4] = [1, 2, 3, 4];
/// A main inventory slot outside the hotbar.
const STORAGE_SLOT: usize = 9;

fn recipe(path: &'static str) -> UntypedRecipeRef {
    let Some(recipe) = REGISTRY.recipes.by_key(&Identifier::vanilla_static(path)) else {
        panic!("vanilla recipe {path} is registered");
    };
    recipe
}

fn crafter(name: &'static str) -> (TestWorld, Arc<Player>, TestConnectionHandles) {
    init_globals();
    let fixture = fresh_test_world(name);
    let handles = test_connection();
    let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Placer", 1)
        .connection(Arc::clone(&handles.connection))
        .build();
    (fixture, player, handles)
}

fn give(player: &Player, slot: usize, stack: ItemStack) {
    player.inventory.lock().set_item(slot, stack);
}

fn slot_item(menu: &Menu, slot: usize) -> ItemStack {
    let Ok(guard) = menu.behavior().lock_all_containers() else {
        panic!("the menu's containers lock");
    };
    menu.behavior().slots()[slot].get_item(&guard).clone()
}

fn planks_in_inventory(player: &Player) -> i32 {
    let inventory = player.inventory.lock();
    (0..36)
        .map(|slot| inventory.get_item(slot))
        .filter(|stack| stack.is(&vanilla_items::OAK_PLANKS))
        .map(ItemStack::count)
        .sum()
}

#[test]
fn placing_a_known_recipe_fills_the_grid_from_the_inventory() {
    let (_world, player, _handles) = crafter("place_fills_grid");
    give(
        &player,
        STORAGE_SLOT,
        ItemStack::with_count(&vanilla_items::OAK_PLANKS, 4),
    );
    let mut menu = inventory_menu(Arc::clone(&player.inventory));

    let action = menu.place_recipe(false, true, recipe("crafting_table"), &player);

    assert_eq!(action, Some(PostPlaceAction::Nothing));
    for slot in INVENTORY_GRID {
        let stack = slot_item(&menu, slot);
        assert!(
            stack.is(&vanilla_items::OAK_PLANKS) && stack.count() == 1,
            "slot {slot}"
        );
    }
    assert_eq!(planks_in_inventory(&player), 0);
    assert!(
        slot_item(&menu, 0).is(&vanilla_items::CRAFTING_TABLE),
        "the result updates"
    );
}

#[test]
fn use_max_items_fills_as_many_as_the_inventory_allows() {
    let (_world, player, _handles) = crafter("place_max_items");
    give(
        &player,
        STORAGE_SLOT,
        ItemStack::with_count(&vanilla_items::OAK_PLANKS, 9),
    );
    let mut menu = inventory_menu(Arc::clone(&player.inventory));

    let _ = menu.place_recipe(true, true, recipe("crafting_table"), &player);

    for slot in INVENTORY_GRID {
        assert_eq!(slot_item(&menu, slot).count(), 2, "slot {slot}");
    }
    assert_eq!(planks_in_inventory(&player), 1);
}

#[test]
fn placing_without_ingredients_sends_the_ghost_recipe() {
    let (_world, player, _handles) = crafter("place_ghost");
    let mut menu = inventory_menu(Arc::clone(&player.inventory));

    let action = menu.place_recipe(false, true, recipe("crafting_table"), &player);

    assert_eq!(action, Some(PostPlaceAction::PlaceGhostRecipe));
}

#[test]
fn placement_returns_grid_items_to_the_inventory_first() {
    let (_world, player, _handles) = crafter("place_returns_grid");
    give(
        &player,
        STORAGE_SLOT,
        ItemStack::with_count(&vanilla_items::OAK_PLANKS, 4),
    );
    let mut menu = inventory_menu(Arc::clone(&player.inventory));
    {
        let Ok(mut guard) = menu.behavior().lock_all_containers() else {
            panic!("the menu's containers lock");
        };
        menu.behavior().slots()[1].set_item(&mut guard, ItemStack::new(&vanilla_items::DIRT));
    }

    let _ = menu.place_recipe(false, true, recipe("crafting_table"), &player);

    assert!(slot_item(&menu, 1).is(&vanilla_items::OAK_PLANKS));
    let inventory = player.inventory.lock();
    assert!((0..36).any(|slot| inventory.get_item(slot).is(&vanilla_items::DIRT)));
}

#[test]
fn furnace_placement_moves_the_input() {
    let (_world, player, _handles) = crafter("place_furnace");
    give(
        &player,
        STORAGE_SLOT,
        ItemStack::with_count(&vanilla_items::IRON_ORE, 3),
    );
    let mut menu = furnace_menu(
        Arc::clone(&player.inventory),
        1,
        ContainerRef::from(SimpleContainer::new(3).into_shared()),
        FurnaceKind::Furnace,
    );

    let action = menu.place_recipe(
        false,
        true,
        recipe("iron_ingot_from_smelting_iron_ore"),
        &player,
    );

    assert_eq!(action, Some(PostPlaceAction::Nothing));
    let input = slot_item(&menu, 0);
    assert!(input.is(&vanilla_items::IRON_ORE) && input.count() == 1);
}

#[test]
fn place_recipe_ignores_unknown_display_ids_and_unknown_recipes() {
    let (_world, player, handles) = crafter("place_packet_guards");
    give(
        &player,
        STORAGE_SLOT,
        ItemStack::with_count(&vanilla_items::OAK_PLANKS, 4),
    );
    let table = recipe("crafting_table");
    let display = REGISTRY.recipes.displays_for(table.key())[0].id;
    let place = |container_id, recipe| SPlaceRecipe {
        container_id,
        recipe,
        use_max_items: false,
    };

    player.handle_place_recipe(place(0, RecipeDisplayId(i32::MAX)));
    player.handle_place_recipe(place(0, display));
    assert_eq!(
        planks_in_inventory(&player),
        4,
        "unknown display, unknown recipe"
    );

    assert_eq!(player.award_recipes(&[table]), 1);
    player.handle_place_recipe(place(7, display));
    player.restore_game_modes(GameType::Spectator, None);
    player.handle_place_recipe(place(0, display));
    assert_eq!(
        planks_in_inventory(&player),
        4,
        "wrong container, spectator"
    );
    assert!(
        !handles
            .sent_packets
            .lock()
            .iter()
            .any(|packet| packet_id(packet) == C_PLACE_GHOST_RECIPE)
    );

    player.restore_game_modes(GameType::Survival, None);
    player.handle_place_recipe(place(0, display));
    assert_eq!(planks_in_inventory(&player), 0, "a known recipe places");
}
