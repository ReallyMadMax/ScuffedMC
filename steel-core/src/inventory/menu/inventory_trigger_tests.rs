//! Vanilla `ServerPlayer.containerListener`: menu broadcasts fire `inventory_changed` for
//! changed player-inventory slots.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use steel_registry::REGISTRY;
use steel_registry::item_stack::ItemStack;
use steel_registry::packets::play::C_RECIPE_BOOK_ADD;
use steel_registry::vanilla_advancements::RECIPES_BUILDING_BLOCKS_OAK_PLANKS;
use steel_registry::vanilla_items;
use steel_utils::Identifier;

use crate::inventory::container::Container as _;
use crate::inventory::menu::kinds::{InventoryKind, inventory_menu};
use crate::player::Player;
use crate::test_support::command::{TestConnectionHandles, packet_id, test_connection};
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};
use steel_utils::Downcast as _;

/// How long a broadcast may take before the test calls it a deadlock.
const DEADLOCK_TIMEOUT: Duration = Duration::from_secs(10);
/// A main inventory slot outside the hotbar.
const INVENTORY_SLOT: usize = 9;

fn player(name: &'static str) -> (TestWorld, Arc<Player>, TestConnectionHandles) {
    let fixture = fresh_test_world(name);
    let handles = test_connection();
    let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Menu", 1)
        .connection(Arc::clone(&handles.connection))
        .build();
    (fixture, player, handles)
}

fn knows_oak_planks(player: &Player) -> bool {
    player
        .recipe_book
        .lock()
        .contains(&Identifier::vanilla_static("oak_planks"))
}

fn broadcast_with_timeout(player: &Arc<Player>) {
    let (sender, receiver) = mpsc::channel();
    let broadcasting = Arc::clone(player);
    let worker = thread::spawn(move || {
        broadcasting.broadcast_inventory_changes();
        let _ = sender.send(());
    });
    assert!(
        receiver.recv_timeout(DEADLOCK_TIMEOUT).is_ok(),
        "the broadcast finishes"
    );
    assert!(worker.join().is_ok());
}

#[test]
fn taking_an_item_into_the_inventory_unlocks_its_recipe() {
    let (_world, player, handles) = player("inventory_trigger_unlock");
    player
        .inventory
        .lock()
        .set_item(INVENTORY_SLOT, ItemStack::new(&vanilla_items::OAK_LOG));

    broadcast_with_timeout(&player);

    assert!(knows_oak_planks(&player));
    assert!(
        handles
            .sent_packets
            .lock()
            .iter()
            .any(|packet| packet_id(packet) == C_RECIPE_BOOK_ADD)
    );
}

#[test]
fn an_unchanged_inventory_fires_nothing_on_the_next_broadcast() {
    let (_world, player, _handles) = player("inventory_trigger_unchanged");
    player
        .inventory
        .lock()
        .set_item(INVENTORY_SLOT, ItemStack::new(&vanilla_items::OAK_LOG));
    broadcast_with_timeout(&player);
    assert!(knows_oak_planks(&player));
    let key = RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key();
    // `has_logs` alone finished the advancement, so it is the only criterion to undo.
    assert!(player.advancements.lock().revoke(key, "has_logs"));
    let Some(planks) = REGISTRY
        .recipes
        .by_key(&Identifier::vanilla_static("oak_planks"))
    else {
        panic!("the oak planks recipe is registered");
    };
    assert!(player.reset_recipes(&[planks]) > 0);

    broadcast_with_timeout(&player);

    assert!(
        !knows_oak_planks(&player),
        "nothing changed, so nothing fired"
    );
}

#[test]
fn crafting_grid_changes_do_not_fire_the_inventory_trigger() {
    let (_world, player, _handles) = player("inventory_trigger_grid");
    let mut menu = inventory_menu(Arc::clone(&player.inventory));
    let Some(kind) = menu.kind().downcast_ref::<InventoryKind>() else {
        panic!("the inventory menu has the inventory kind");
    };
    kind.crafting_container()
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::OAK_LOG));

    menu.broadcast_changes(&player);

    assert!(!knows_oak_planks(&player));
}
