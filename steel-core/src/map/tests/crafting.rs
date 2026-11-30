//! Map crafting in crafting grids (extending and cloning) and other crafted results.

use std::sync::Arc;

use steel_registry::data_components::components::{MapId, MapPostProcessing};
use steel_registry::data_components::vanilla_components::{MAP_ID, MAP_POST_PROCESSING};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::BlockPos;
use steel_utils::locks::IntoShared as _;
use steel_utils::types::GameType;

use super::{FLOOR_Y, loaded_world, new_map, place, replace, set, slot_item};
use crate::behavior::ItemBehavior as _;
use crate::behavior::items::MapItem;
use crate::block_entity::entities::FurnaceKind;
use crate::entity::next_entity_id;
use crate::inventory::click::{Click, MouseButton, SwapTarget};
use crate::inventory::container::{Container as _, SimpleContainer};
use crate::inventory::lock::ContainerRef;
use crate::inventory::menu::Menu;
use crate::inventory::menu::kinds::{crafting, furnace_menu, inventory_menu};
use crate::map::MAX_SCALE;
use crate::player::Player;
use crate::player::player_inventory::PlayerInventory;
use crate::test_support::{TestPlayerBuilder, TestWorld};
use crate::world::World;

/// Both crafting menus put their result in slot 0 and the grid right after it.
const RESULT_SLOT: usize = 0;
const FIRST_GRID_SLOT: usize = 1;
const TABLE_GRID_SLOTS: usize = 9;
const TABLE_CENTER_SLOT: usize = FIRST_GRID_SLOT + TABLE_GRID_SLOTS / 2;
/// Vanilla `TransmuteRecipe.MAX_MATERIAL_COUNT`.
const MAX_CLONED_MAPS: i32 = 8;

fn crafting_table(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    let fixture = loaded_world(key, 0);
    let pos = BlockPos::new(0, FLOOR_Y + 1, 0);
    set(
        &fixture.world,
        pos,
        vanilla_blocks::CRAFTING_TABLE.default_state(),
    );
    let player =
        TestPlayerBuilder::new(Arc::clone(&fixture.world), "Cartographer", next_entity_id())
            .build();
    let menu = crafting(Arc::clone(&player.inventory), 1, pos);
    (fixture, player, menu)
}

/// Surrounds `map` with paper in the crafting table grid.
fn fill_extending_grid(menu: &mut Menu, player: &Player, map: &ItemStack) {
    for slot in FIRST_GRID_SLOT..FIRST_GRID_SLOT + TABLE_GRID_SLOTS {
        let stack = if slot == TABLE_CENTER_SLOT {
            map.clone()
        } else {
            ItemStack::new(&vanilla_items::PAPER)
        };
        place(menu, player, slot, stack);
    }
}

fn grid_is_empty(menu: &Menu) -> bool {
    (FIRST_GRID_SLOT..FIRST_GRID_SLOT + TABLE_GRID_SLOTS)
        .all(|slot| slot_item(menu, slot).is_empty())
}

const fn next_id(id: MapId) -> MapId {
    MapId::new(id.id() + 1)
}

fn map_scale(world: &World, id: MapId) -> u8 {
    world.get_map_data(id).expect("a stored map").lock().scale()
}

#[test]
fn a_crafting_table_extends_a_map_into_a_new_zoomed_map() {
    let (fixture, player, mut menu) = crafting_table("map_extending_table");
    let world = &fixture.world;
    let (id, original, map) = new_map(world, 0, 0, 0);
    original.lock().set_color(1, 2, 33);
    fill_extending_grid(&mut menu, &player, &map);

    let result = slot_item(&menu, RESULT_SLOT);
    assert_eq!(result.get(MAP_ID), Some(&id));
    assert_eq!(
        result.get(MAP_POST_PROCESSING),
        Some(&MapPostProcessing::Scale)
    );

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    let taken = menu.behavior().carried().clone();
    assert_eq!(taken.get(MAP_ID), Some(&next_id(id)));
    assert!(!taken.has(MAP_POST_PROCESSING));
    let zoomed = world.get_map_data(next_id(id)).expect("the zoomed map");
    let zoomed = zoomed.lock();
    assert_eq!(
        (zoomed.scale(), zoomed.center_x(), zoomed.center_z()),
        (1, 64, 64)
    );
    assert!(zoomed.colors().iter().all(|&color| color == 0));
    assert!(grid_is_empty(&menu));
    assert!(slot_item(&menu, RESULT_SLOT).is_empty());
}

#[test]
fn a_crafting_table_extends_locked_maps_but_not_unknown_or_fully_zoomed_ones() {
    let (fixture, player, mut menu) = crafting_table("map_extending_refusals");
    let world = &fixture.world;
    let (_, _, widest) = new_map(world, 0, 0, MAX_SCALE);
    fill_extending_grid(&mut menu, &player, &widest);
    assert!(slot_item(&menu, RESULT_SLOT).is_empty(), "at max scale");

    let mut unknown = ItemStack::new(&vanilla_items::FILLED_MAP);
    unknown.set(MAP_ID, MapId::new(i32::MAX));
    replace(&mut menu, &player, TABLE_CENTER_SLOT, unknown);
    assert!(slot_item(&menu, RESULT_SLOT).is_empty(), "no saved data");

    // Vanilla's matcher only checks the scale, unlike the cartography table.
    let (locked_id, original, mut locked) = new_map(world, 0, 0, 0);
    locked.set(MAP_POST_PROCESSING, MapPostProcessing::Lock);
    MapItem.on_crafted_post_process(&mut locked, world);
    assert_ne!(locked.get(MAP_ID), Some(&locked_id));
    assert!(!original.lock().is_locked());
    replace(&mut menu, &player, TABLE_CENTER_SLOT, locked);
    assert!(!slot_item(&menu, RESULT_SLOT).is_empty(), "a locked map");
}

#[test]
fn shift_clicking_an_extended_map_zooms_it_and_like_vanilla_one_discarded_copy() {
    let (fixture, player, mut menu) = crafting_table("map_extending_shift_click");
    let world = &fixture.world;
    let (id, _, map) = new_map(world, 0, 0, 0);
    fill_extending_grid(&mut menu, &player, &map);

    menu.clicked(Click::QuickMove { slot: RESULT_SLOT }, &player);

    let moved: Vec<_> = {
        let inventory = player.inventory.lock();
        inventory
            .items()
            .iter()
            .filter(|stack| stack.is(&vanilla_items::FILLED_MAP))
            .cloned()
            .collect()
    };
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].count(), 1);
    assert_eq!(moved[0].get(MAP_ID), Some(&next_id(id)));
    assert!(!moved[0].has(MAP_POST_PROCESSING));
    assert_eq!(map_scale(world, next_id(id)), 1);
    // `CraftingMenu.quickMoveStack` crafts its pre-move copy too, then drops it.
    assert_eq!(map_scale(world, next_id(next_id(id))), 1);
    assert!(grid_is_empty(&menu));
}

#[test]
fn a_failed_extended_map_shift_click_keeps_the_zoomed_map_without_using_more_ids() {
    let (fixture, player, mut menu) = crafting_table("map_extending_failed_shift_click");
    let world = &fixture.world;
    let (id, _, map) = new_map(world, 0, 0, 0);
    fill_extending_grid(&mut menu, &player, &map);
    {
        let mut inventory = player.inventory.lock();
        for slot in PlayerInventory::HOTBAR.chain(PlayerInventory::MAIN) {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
    }

    // Vanilla zooms the result in place before it finds no room, and keeps it.
    for _ in 0..2 {
        menu.clicked(Click::QuickMove { slot: RESULT_SLOT }, &player);
    }

    let kept = slot_item(&menu, RESULT_SLOT);
    assert_eq!(kept.get(MAP_ID), Some(&next_id(id)));
    assert!(!kept.has(MAP_POST_PROCESSING));
    assert!(world.get_map_data(next_id(next_id(id))).is_none());

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    assert_eq!(
        menu.behavior().carried().get(MAP_ID),
        Some(&next_id(id)),
        "the kept map is the one taken"
    );
    assert!(world.get_map_data(next_id(next_id(id))).is_none());
    assert!(grid_is_empty(&menu));
}

#[test]
fn a_hotbar_swap_takes_the_extended_map_zoomed() {
    let (fixture, player, mut menu) = crafting_table("map_extending_swap");
    let world = &fixture.world;
    let (id, _, map) = new_map(world, 0, 0, 0);
    fill_extending_grid(&mut menu, &player, &map);

    menu.clicked(
        Click::Swap {
            slot: RESULT_SLOT,
            with: SwapTarget::Hotbar(0),
        },
        &player,
    );

    let swapped = player.inventory.lock().get_item(0).clone();
    assert_eq!(swapped.get(MAP_ID), Some(&next_id(id)));
    assert!(!swapped.has(MAP_POST_PROCESSING));
    assert_eq!(map_scale(world, next_id(id)), 1);
    assert!(grid_is_empty(&menu));
}

#[test]
fn a_creative_clone_of_an_extended_map_is_zoomed_without_crafting_it() {
    let (fixture, player, mut menu) = crafting_table("map_extending_clone");
    let world = &fixture.world;
    player.restore_game_modes(GameType::Creative, None);
    let (id, _, map) = new_map(world, 0, 0, 0);
    fill_extending_grid(&mut menu, &player, &map);

    menu.clicked(Click::Clone { slot: RESULT_SLOT }, &player);

    let clone = menu.behavior().carried().clone();
    assert_eq!(clone.count(), clone.max_stack_size());
    assert_eq!(clone.get(MAP_ID), Some(&next_id(id)));
    assert!(!clone.has(MAP_POST_PROCESSING));
    assert_eq!(map_scale(world, next_id(id)), 1);
    assert!(!grid_is_empty(&menu), "cloning consumes nothing");
}

#[test]
fn map_cloning_makes_one_copy_per_empty_map() {
    let (fixture, player, mut menu) = crafting_table("map_cloning_table");
    let world = &fixture.world;
    let (id, _, map) = new_map(world, 0, 0, 0);
    place(&mut menu, &player, FIRST_GRID_SLOT, map.clone());
    for slot in FIRST_GRID_SLOT + 1..=FIRST_GRID_SLOT + MAX_CLONED_MAPS as usize {
        place(
            &mut menu,
            &player,
            slot,
            ItemStack::new(&vanilla_items::MAP),
        );
    }

    let result = slot_item(&menu, RESULT_SLOT);
    assert!(result.is(&vanilla_items::FILLED_MAP));
    assert_eq!(result.count(), 1 + MAX_CLONED_MAPS);
    assert_eq!(result.get(MAP_ID), Some(&id));
    assert!(!result.has(MAP_POST_PROCESSING));

    // The 2x2 inventory grid clones too.
    let mut inventory = inventory_menu(Arc::clone(&player.inventory));
    place(&mut inventory, &player, FIRST_GRID_SLOT, map);
    place(
        &mut inventory,
        &player,
        FIRST_GRID_SLOT + 1,
        ItemStack::new(&vanilla_items::MAP),
    );
    inventory.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    let taken = inventory.behavior().carried().clone();
    assert_eq!(taken.count(), 2);
    assert_eq!(taken.get(MAP_ID), Some(&id));
    assert!(world.get_map_data(next_id(id)).is_none(), "no new map");
}

#[test]
fn furnace_output_is_post_processed_when_taken_like_any_crafted_result() {
    /// The furnace menu's output slot.
    const FURNACE_RESULT_SLOT: usize = 2;
    let fixture = loaded_world("map_furnace_output", 0);
    let world = &fixture.world;
    let player = TestPlayerBuilder::new(Arc::clone(world), "Smelter", next_entity_id()).build();
    let furnace = SimpleContainer::new(FURNACE_RESULT_SLOT + 1).into_shared();
    let mut menu = furnace_menu(
        Arc::clone(&player.inventory),
        1,
        ContainerRef::from(Arc::clone(&furnace)),
        FurnaceKind::Furnace,
    );
    let (id, _, map) = new_map(world, 0, 0, 0);
    let mut output = map.copy_with_count(1);
    output.set(MAP_POST_PROCESSING, MapPostProcessing::Lock);
    furnace.lock().set_item(FURNACE_RESULT_SLOT, output);

    menu.clicked(
        Click::Pickup {
            slot: FURNACE_RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    let taken = menu.behavior().carried();
    assert_eq!(taken.get(MAP_ID), Some(&next_id(id)));
    assert!(!taken.has(MAP_POST_PROCESSING));
    let locked = world.get_map_data(next_id(id)).expect("the locked map");
    assert!(locked.lock().is_locked());
}
