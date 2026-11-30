//! The mount inventory menu (vanilla `NautilusInventoryMenu`): a saddle and an armor slot.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

use super::{IN_WATER, interact, nautilus, sea, shared, spawn_player, tame_nautilus};
use crate::entity::Mob as _;
use crate::inventory::click::Click;
use crate::inventory::container::Container as _;
use crate::inventory::menu::kinds::{
    SLOT_BODY_ARMOR, SLOT_INVENTORY_START, SLOT_SADDLE, nautilus_inventory_menu,
};

/// The player's main inventory and hotbar under the mount slots.
const PLAYER_SLOTS: usize = 36;
/// The player's main inventory rows above the hotbar.
const PLAYER_MAIN_SLOTS: usize = 27;

#[test]
fn a_sneaking_owner_opens_a_tame_nautiluss_inventory() {
    let fixture = sea("nautilus_menu_open");
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", IN_WATER + DVec3::X);
    let tame = tame_nautilus(world, IN_WATER, &owner);
    owner.set_crouching(true);

    interact(&owner, &tame);

    assert!(owner.has_container_open());
}

#[test]
fn a_wild_nautilus_keeps_its_inventory_shut() {
    let fixture = sea("nautilus_menu_wild");
    let world = &fixture.world;
    let player = spawn_player(world, "Stranger", IN_WATER + DVec3::X);
    let wild = nautilus(world, IN_WATER);
    player.set_crouching(true);

    interact(&player, &wild);

    assert!(!player.has_container_open());
}

#[test]
fn shift_clicking_fills_the_saddle_and_armor_slots_and_back() {
    let fixture = sea("nautilus_menu_quick_move");
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", IN_WATER + DVec3::X);
    let tame = tame_nautilus(world, IN_WATER, &owner);
    {
        let mut inventory = owner.inventory.lock();
        inventory.set_item(0, ItemStack::new(&vanilla_items::SADDLE));
        inventory.set_item(1, ItemStack::new(&vanilla_items::IRON_NAUTILUS_ARMOR));
    }
    let mut menu = nautilus_inventory_menu(Arc::clone(&owner.inventory), 1, &shared(&tame));
    assert_eq!(
        menu.behavior().slots().len(),
        SLOT_INVENTORY_START + PLAYER_SLOTS,
        "a nautilus has no chest"
    );
    let hotbar = |index: usize| SLOT_INVENTORY_START + PLAYER_MAIN_SLOTS + index;

    menu.clicked(Click::QuickMove { slot: hotbar(1) }, &owner);
    assert!(tame.is_wearing_body_armor());
    menu.clicked(Click::QuickMove { slot: hotbar(0) }, &owner);
    assert!(tame.is_saddled());

    menu.clicked(Click::QuickMove { slot: SLOT_SADDLE }, &owner);
    assert!(!tame.is_saddled());
    menu.clicked(
        Click::QuickMove {
            slot: SLOT_BODY_ARMOR,
        },
        &owner,
    );
    assert!(!tame.is_wearing_body_armor());
}
