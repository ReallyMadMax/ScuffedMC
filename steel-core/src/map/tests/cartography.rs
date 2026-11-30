//! The cartography table menu: zooming, locking and cloning maps.

use std::mem;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::{MapId, MapPostProcessing};
use steel_registry::data_components::vanilla_components::{MAP_ID, MAP_POST_PROCESSING};
use steel_registry::item_stack::ItemStack;
use steel_registry::{RegistryEntry as _, sound_events, vanilla_blocks, vanilla_items};
use steel_utils::BlockPos;
use steel_utils::types::GameType;

use super::{
    FLOOR_Y, Packets, loaded_world, new_map, place, player_at, replace, set, set_silently,
    slot_item, sound_ids,
};
use crate::behavior::ItemBehavior as _;
use crate::behavior::items::MapItem;
use crate::inventory::click::{Click, MouseButton};
use crate::inventory::container::Container as _;
use crate::inventory::menu::kinds::cartography_table;
use crate::inventory::menu::{FillDirection, Menu};
use crate::map::{MAP_SIZE, MAX_SCALE};
use crate::player::Player;
use crate::player::player_inventory::PlayerInventory;
use crate::test_support::{TestWorld, advance_test_game_time_to};
use crate::world::World;

const MAP_SLOT: usize = 0;
const ADDITIONAL_SLOT: usize = 1;
const RESULT_SLOT: usize = 2;
const FIRST_MAIN_SLOT: usize = 3;
const FIRST_HOTBAR_SLOT: usize = 30;
/// Player inventory index of the first main-inventory slot.
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;
const TABLE_POS: BlockPos = BlockPos::new(0, FLOOR_Y + 1, 0);

struct Table {
    fixture: TestWorld,
    player: Arc<Player>,
    packets: Packets,
    menu: Menu,
}

impl Table {
    fn new(key: &'static str) -> Self {
        let fixture = loaded_world(key, 0);
        set(
            &fixture.world,
            TABLE_POS,
            vanilla_blocks::CARTOGRAPHY_TABLE.default_state(),
        );
        let (player, packets) =
            player_at(&fixture.world, "Cartographer", DVec3::new(0.5, 65.0, 2.5));
        let menu = cartography_table(Arc::clone(&player.inventory), 1, TABLE_POS, &fixture.world);
        Self {
            fixture,
            player,
            packets,
            menu,
        }
    }

    fn world(&self) -> &Arc<World> {
        &self.fixture.world
    }

    fn place(&mut self, slot: usize, stack: ItemStack) {
        place(&mut self.menu, &self.player, slot, stack);
    }

    fn slot(&self, slot: usize) -> ItemStack {
        slot_item(&self.menu, slot)
    }

    /// Picks the result up and returns it.
    fn take_result(&mut self) -> ItemStack {
        self.menu.clicked(
            Click::Pickup {
                slot: RESULT_SLOT,
                button: MouseButton::Left,
            },
            &self.player,
        );
        mem::take(self.menu.behavior_mut().carried_mut())
    }

    fn take_sounds(&self) -> usize {
        let take_sound = sound_events::UI_CARTOGRAPHY_TABLE_TAKE_RESULT.id() as i32;
        sound_ids(&self.packets)
            .into_iter()
            .filter(|&id| id == take_sound)
            .count()
    }

    /// Fills every player slot so nothing can be shift-clicked into the inventory.
    fn fill_inventory(&self) {
        let mut inventory = self.player.inventory.lock();
        for slot in PlayerInventory::HOTBAR.chain(PlayerInventory::MAIN) {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
    }

    /// Clicks `slot` with `carried` on the cursor, then empties the cursor.
    fn click_holding(&mut self, slot: usize, carried: ItemStack) {
        *self.menu.behavior_mut().carried_mut() = carried;
        self.menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            &self.player,
        );
        *self.menu.behavior_mut().carried_mut() = ItemStack::empty();
    }

    fn inventory_maps(&self) -> Vec<ItemStack> {
        self.player
            .inventory
            .lock()
            .items()
            .iter()
            .filter(|stack| stack.is(&vanilla_items::FILLED_MAP))
            .cloned()
            .collect()
    }
}

fn post_processed(map: &ItemStack, post_processing: MapPostProcessing) -> ItemStack {
    let mut result = map.copy_with_count(1);
    result.set(MAP_POST_PROCESSING, post_processing);
    result
}

/// A locked copy of a new map, made like the table makes one.
fn locked_map(world: &Arc<World>) -> ItemStack {
    let (_, _, map) = new_map(world, 0, 0, 0);
    let mut locked = post_processed(&map, MapPostProcessing::Lock);
    MapItem.on_crafted_post_process(&mut locked, world);
    locked
}

fn pixel(world: &World, id: MapId) -> u8 {
    world
        .get_map_data(id)
        .expect("a stored map")
        .lock()
        .colors()[1 + 2 * MAP_SIZE as usize]
}

#[test]
fn paper_zooms_one_map_into_a_new_map_one_scale_out() {
    let mut table = Table::new("cartography_zoom");
    let (id, original, map) = new_map(table.world(), 0, 0, 0);
    original.lock().set_color(1, 2, 33);
    table.place(MAP_SLOT, map.copy_with_count(2));
    table.place(
        ADDITIONAL_SLOT,
        ItemStack::with_count(&vanilla_items::PAPER, 2),
    );

    let result = table.slot(RESULT_SLOT);
    assert!(ItemStack::matches(
        &result,
        &post_processed(&map, MapPostProcessing::Scale)
    ));

    let zoomed = table.take_result();
    let zoomed_id = *zoomed.get(MAP_ID).expect("a map id");
    assert_ne!(zoomed_id, id);
    assert_eq!(zoomed.count(), 1);
    assert!(!zoomed.has(MAP_POST_PROCESSING));
    let data = table
        .world()
        .get_map_data(zoomed_id)
        .expect("the zoomed map");
    let data = data.lock();
    assert_eq!(
        (data.scale(), data.center_x(), data.center_z()),
        (1, 64, 64)
    );
    assert!(data.colors().iter().all(|&color| color == 0));
    assert!(!data.is_locked());

    assert_eq!(table.slot(MAP_SLOT).count(), 1);
    assert_eq!(table.slot(ADDITIONAL_SLOT).count(), 1);
    assert!(
        ItemStack::matches(&table.slot(RESULT_SLOT), &result),
        "set up again"
    );
}

#[test]
fn a_glass_pane_locks_a_copy_under_a_new_id_with_frozen_colors() {
    let mut table = Table::new("cartography_lock");
    let (id, original, map) = new_map(table.world(), 0, 0, 0);
    original.lock().set_color(1, 2, 33);
    table.place(MAP_SLOT, map.clone());
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::GLASS_PANE));
    assert!(ItemStack::matches(
        &table.slot(RESULT_SLOT),
        &post_processed(&map, MapPostProcessing::Lock)
    ));

    let locked = table.take_result();

    let locked_id = *locked.get(MAP_ID).expect("a map id");
    assert_ne!(locked_id, id);
    assert!(!locked.has(MAP_POST_PROCESSING));
    let data = table
        .world()
        .get_map_data(locked_id)
        .expect("the locked map");
    assert!(data.lock().is_locked());
    assert!(!original.lock().is_locked());
    original.lock().set_color(1, 2, 44);
    assert_eq!(pixel(table.world(), locked_id), 33);
    assert!(table.slot(MAP_SLOT).is_empty() && table.slot(ADDITIONAL_SLOT).is_empty());
    assert!(table.slot(RESULT_SLOT).is_empty());
}

#[test]
fn an_empty_map_clones_any_map_into_two_copies_of_the_same_id() {
    let mut table = Table::new("cartography_clone");
    let locked = locked_map(table.world());
    let id = *locked.get(MAP_ID).expect("a map id");
    table.place(MAP_SLOT, locked.clone());
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::MAP));
    assert!(ItemStack::matches(
        &table.slot(RESULT_SLOT),
        &locked.copy_with_count(2)
    ));

    let copies = table.take_result();

    assert_eq!(copies.count(), 2);
    assert_eq!(copies.get(MAP_ID), Some(&id));
    assert!(
        table
            .world()
            .get_map_data(MapId::new(id.id() + 1))
            .is_none(),
        "cloning makes no new map"
    );
}

#[test]
fn locked_fully_zoomed_or_unextendable_maps_are_refused() {
    let mut table = Table::new("cartography_refusals");
    let locked = locked_map(table.world());
    table.place(MAP_SLOT, locked);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    assert!(table.slot(RESULT_SLOT).is_empty(), "paper on a locked map");
    replace(
        &mut table.menu,
        &table.player,
        ADDITIONAL_SLOT,
        ItemStack::new(&vanilla_items::GLASS_PANE),
    );
    assert!(table.slot(RESULT_SLOT).is_empty(), "relocking");

    let (_, _, widest) = new_map(table.world(), 0, 0, MAX_SCALE);
    replace(&mut table.menu, &table.player, MAP_SLOT, widest);
    replace(
        &mut table.menu,
        &table.player,
        ADDITIONAL_SLOT,
        ItemStack::new(&vanilla_items::PAPER),
    );
    assert!(table.slot(RESULT_SLOT).is_empty(), "at max scale");

    // The map slot takes anything with a map id, but only maps zoom.
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    let mut not_a_map = ItemStack::new(&vanilla_items::PAPER);
    not_a_map.set(MAP_ID, *map.get(MAP_ID).expect("a map id"));
    replace(&mut table.menu, &table.player, MAP_SLOT, not_a_map);
    assert!(table.slot(RESULT_SLOT).is_empty(), "not an extendable map");
}

#[test]
fn input_slots_only_take_maps_and_paper_map_or_glass_pane() {
    let table = Table::new("cartography_slot_rules");
    let slots = table.menu.behavior().slots();
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    assert!(slots[MAP_SLOT].may_place(&map));
    assert!(!slots[MAP_SLOT].may_place(&ItemStack::new(&vanilla_items::MAP)));
    for item in [
        &vanilla_items::PAPER,
        &vanilla_items::MAP,
        &vanilla_items::GLASS_PANE,
    ] {
        assert!(slots[ADDITIONAL_SLOT].may_place(&ItemStack::new(item)));
    }
    assert!(!slots[ADDITIONAL_SLOT].may_place(&map));
    assert!(!slots[ADDITIONAL_SLOT].may_place(&ItemStack::new(&vanilla_items::DIRT)));
    assert!(!slots[RESULT_SLOT].may_place(&map));
}

#[test]
fn a_map_without_saved_data_leaves_the_last_result_like_vanilla() {
    let mut table = Table::new("cartography_unknown_map");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    let result = table.slot(RESULT_SLOT);
    assert!(!result.is_empty());

    let mut unknown = ItemStack::new(&vanilla_items::FILLED_MAP);
    unknown.set(MAP_ID, MapId::new(i32::MAX));
    replace(&mut table.menu, &table.player, MAP_SLOT, unknown);

    assert!(ItemStack::matches(&table.slot(RESULT_SLOT), &result));
}

#[test]
fn shift_clicking_the_result_zooms_each_copy_with_one_take_sound_per_tick() {
    let mut table = Table::new("cartography_shift_click");
    // Like vanilla's `lastSoundTime`, the throttle starts at tick 0.
    advance_test_game_time_to(table.world(), 1);
    let (id, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map.copy_with_count(2));
    table.place(
        ADDITIONAL_SLOT,
        ItemStack::with_count(&vanilla_items::PAPER, 3),
    );

    table
        .menu
        .clicked(Click::QuickMove { slot: RESULT_SLOT }, &table.player);

    let zoomed = table.inventory_maps();
    assert_eq!(zoomed.len(), 2, "each copy is zoomed on its own");
    let ids: Vec<_> = zoomed
        .iter()
        .map(|map| *map.get(MAP_ID).expect("a map id"))
        .collect();
    assert!(ids[0] != ids[1] && !ids.contains(&id));
    assert!(zoomed.iter().all(|map| !map.has(MAP_POST_PROCESSING)));
    assert!(ids.iter().all(|&id| {
        table
            .world()
            .get_map_data(id)
            .is_some_and(|data| data.lock().scale() == 1)
    }));
    assert!(table.slot(MAP_SLOT).is_empty());
    assert_eq!(table.slot(ADDITIONAL_SLOT).count(), 1);
    assert!(table.slot(RESULT_SLOT).is_empty());
    assert_eq!(table.take_sounds(), 1);

    table.place(MAP_SLOT, map);
    let _ = table.take_result();
    assert_eq!(table.take_sounds(), 1, "same tick");
    let next_tick = table.world().game_time() + 1;
    advance_test_game_time_to(table.world(), next_tick);
    table.place(MAP_SLOT, new_map(table.world(), 0, 0, 0).2);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    let _ = table.take_result();
    assert_eq!(table.take_sounds(), 2);
}

#[test]
fn a_failed_result_shift_click_keeps_the_zoomed_map_without_using_more_ids() {
    let mut table = Table::new("cartography_failed_shift_click");
    let (id, _, map) = new_map(table.world(), 0, 0, 0);
    let zoomed_id = MapId::new(id.id() + 1);
    let unused_id = MapId::new(id.id() + 2);
    table.place(MAP_SLOT, map);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    table.fill_inventory();

    // Vanilla zooms the result in place before it finds no room, and keeps it.
    for _ in 0..2 {
        table
            .menu
            .clicked(Click::QuickMove { slot: RESULT_SLOT }, &table.player);
    }
    table.click_holding(
        FIRST_MAIN_SLOT,
        ItemStack::with_count(&vanilla_items::DIRT, 64),
    );

    let kept = table.slot(RESULT_SLOT);
    assert_eq!(kept.get(MAP_ID), Some(&zoomed_id));
    assert!(!kept.has(MAP_POST_PROCESSING));
    assert!(table.world().get_map_data(unused_id).is_none());

    table
        .player
        .inventory
        .lock()
        .set_item(0, ItemStack::empty());
    table
        .menu
        .clicked(Click::QuickMove { slot: RESULT_SLOT }, &table.player);

    assert_eq!(
        table.player.inventory.lock().get_item(0).get(MAP_ID),
        Some(&zoomed_id)
    );
    assert!(table.world().get_map_data(unused_id).is_none());
    assert!(table.slot(MAP_SLOT).is_empty());
    assert!(table.slot(RESULT_SLOT).is_empty());
}

#[test]
fn only_table_container_changes_set_the_result_up_again() {
    let mut table = Table::new("cartography_change_notifications");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::GLASS_PANE));
    let locking = table.slot(RESULT_SLOT);
    // Like a stack vanilla changes in place, this tells the menu nothing.
    set_silently(
        &table.menu,
        RESULT_SLOT,
        ItemStack::new(&vanilla_items::STONE),
    );

    table.click_holding(FIRST_MAIN_SLOT, ItemStack::empty());
    assert!(table.slot(RESULT_SLOT).is(&vanilla_items::STONE));

    // A result click that changes nothing still marks the result container changed.
    table.click_holding(RESULT_SLOT, ItemStack::new(&vanilla_items::DIRT));
    assert!(ItemStack::matches(&table.slot(RESULT_SLOT), &locking));
}

#[test]
fn shift_clicking_player_items_sorts_them_into_their_slots() {
    let mut table = Table::new("cartography_quick_move");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    let quick_move = |table: &mut Table, inventory_index: usize, stack: ItemStack| {
        table
            .player
            .inventory
            .lock()
            .set_item(inventory_index, stack);
        let slot = if inventory_index < FIRST_MAIN_INVENTORY_INDEX {
            FIRST_HOTBAR_SLOT + inventory_index
        } else {
            FIRST_MAIN_SLOT + inventory_index - FIRST_MAIN_INVENTORY_INDEX
        };
        table.menu.clicked(Click::QuickMove { slot }, &table.player);
    };

    quick_move(&mut table, FIRST_MAIN_INVENTORY_INDEX, map.clone());
    assert!(ItemStack::matches(&table.slot(MAP_SLOT), &map));
    quick_move(
        &mut table,
        FIRST_MAIN_INVENTORY_INDEX,
        ItemStack::new(&vanilla_items::GLASS_PANE),
    );
    assert!(table.slot(ADDITIONAL_SLOT).is(&vanilla_items::GLASS_PANE));

    let dirt = ItemStack::new(&vanilla_items::DIRT);
    quick_move(&mut table, FIRST_MAIN_INVENTORY_INDEX, dirt.clone());
    assert!(
        table
            .player
            .inventory
            .lock()
            .get_item(0)
            .is(&vanilla_items::DIRT)
    );
    quick_move(&mut table, 1, dirt);
    assert!(
        table
            .player
            .inventory
            .lock()
            .get_item(FIRST_MAIN_INVENTORY_INDEX)
            .is(&vanilla_items::DIRT)
    );

    table
        .menu
        .clicked(Click::QuickMove { slot: MAP_SLOT }, &table.player);
    assert!(table.slot(MAP_SLOT).is_empty());
    assert_eq!(table.inventory_maps().len(), 1);
}

#[test]
fn a_creative_clone_of_the_result_is_post_processed() {
    let mut table = Table::new("cartography_creative_clone");
    table.player.restore_game_modes(GameType::Creative, None);
    let (id, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::GLASS_PANE));

    table
        .menu
        .clicked(Click::Clone { slot: RESULT_SLOT }, &table.player);

    let clone = table.menu.behavior().carried().clone();
    assert_eq!(clone.count(), clone.max_stack_size());
    let clone_id = *clone.get(MAP_ID).expect("a map id");
    assert_ne!(clone_id, id);
    assert!(!clone.has(MAP_POST_PROCESSING));
    let data = table
        .world()
        .get_map_data(clone_id)
        .expect("the locked map");
    assert!(data.lock().is_locked());
    assert!(!table.slot(MAP_SLOT).is_empty(), "cloning consumes nothing");
}

#[test]
fn the_menu_stays_valid_while_its_table_does() {
    let table = Table::new("cartography_still_valid");
    assert!(table.menu.still_valid(&table.player));

    set(
        table.world(),
        TABLE_POS,
        vanilla_blocks::CRAFTING_TABLE.default_state(),
    );

    assert!(!table.menu.still_valid(&table.player));
}

#[test]
fn taking_an_input_back_out_clears_the_result() {
    let mut table = Table::new("cartography_input_removed");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map);
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    assert!(!table.slot(RESULT_SLOT).is_empty());

    table.menu.clicked(
        Click::Pickup {
            slot: ADDITIONAL_SLOT,
            button: MouseButton::Left,
        },
        &table.player,
    );

    assert!(table.menu.behavior().carried().is(&vanilla_items::PAPER));
    assert!(table.slot(RESULT_SLOT).is_empty());
}

#[test]
fn collecting_matching_maps_leaves_the_result_alone() {
    let mut table = Table::new("cartography_pickup_all");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map.clone());
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::MAP));
    assert!(ItemStack::matches(
        &table.slot(RESULT_SLOT),
        &map.copy_with_count(2)
    ));

    *table.menu.behavior_mut().carried_mut() = map;
    table.menu.clicked(
        Click::PickupAll {
            slot: FIRST_HOTBAR_SLOT,
            direction: FillDirection::Forward,
        },
        &table.player,
    );

    assert_eq!(
        table.menu.behavior().carried().count(),
        2,
        "the map slot's map but not the result's copies"
    );
    assert!(
        table.slot(ADDITIONAL_SLOT).is(&vanilla_items::MAP),
        "nothing was cloned"
    );
}

#[test]
fn closing_the_table_returns_its_inputs_and_drops_the_result() {
    let mut table = Table::new("cartography_close");
    let (_, _, map) = new_map(table.world(), 0, 0, 0);
    table.place(MAP_SLOT, map.clone());
    table.place(ADDITIONAL_SLOT, ItemStack::new(&vanilla_items::PAPER));
    assert!(!table.slot(RESULT_SLOT).is_empty());

    table.menu.removed(&table.player);

    assert!(table.slot(MAP_SLOT).is_empty());
    assert!(table.slot(RESULT_SLOT).is_empty());
    let inventory = table.player.inventory.lock();
    assert!(
        inventory
            .items()
            .iter()
            .any(|stack| ItemStack::matches(stack, &map))
    );
    assert!(
        inventory
            .items()
            .iter()
            .any(|stack| stack.is(&vanilla_items::PAPER))
    );
}
