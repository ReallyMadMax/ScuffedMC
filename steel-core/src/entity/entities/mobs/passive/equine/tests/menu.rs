//! The mount inventory menu (vanilla `HorseInventoryMenu`) and its screen packet.

use std::sync::Arc;

use steel_protocol::packets::game::PlayerCommandAction;
use steel_protocol::packets::game::SPlayerCommand;
use steel_registry::item_stack::ItemStack;
use steel_registry::packets::play::C_MOUNT_SCREEN_OPEN;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo as _;

use super::super::{DonkeyEntity, HorseEntity};
use super::{field, interact, on_floor, packet_bodies, ride, shared, spawn, spawn_player, tame};
use crate::entity::{AbstractChestedHorse, AbstractHorse, Entity, LivingEntity, Mob, SharedEntity};
use crate::inventory::click::Click;
use crate::inventory::container::Container;
use crate::inventory::equipment::EquipmentSlot;
use crate::inventory::menu::Menu;
use crate::inventory::menu::kinds::{SLOT_BODY_ARMOR, SLOT_SADDLE, horse_inventory_menu};
use crate::player::Player;

/// Mount, armor, then the 36 player slots.
const PLAYER_SLOTS: usize = 36;

fn mount_screen(container_id: i32, columns: i32, entity_id: i32) -> Vec<u8> {
    let mut bytes = Vec::new();
    VarInt(container_id)
        .write(&mut bytes)
        .expect("the container id encodes");
    VarInt(columns)
        .write(&mut bytes)
        .expect("the columns encode");
    bytes.extend_from_slice(&entity_id.to_be_bytes());
    bytes
}

fn menu_for(player: &Player, horse: &SharedEntity) -> Menu {
    horse_inventory_menu(Arc::clone(&player.inventory), 1, horse)
}

/// Shift-clicks menu slot `slot`.
fn quick_move(menu: &mut Menu, player: &Player, slot: usize) {
    menu.clicked(Click::QuickMove { slot }, player);
}

#[test]
fn sneaking_on_a_tamed_horse_opens_its_mount_screen() {
    let fixture = field("horse_menu_open");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, packets) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(horse.as_ref());
    player.set_crouching(true);

    assert!(interact(&player, horse.as_ref()).consumes_action());

    let screens = packet_bodies(&packets, C_MOUNT_SCREEN_OPEN);
    assert_eq!(screens.len(), 1);
    assert_eq!(screens[0][1..], mount_screen(0, 0, horse.id())[1..]);
}

#[test]
fn a_chested_donkey_opens_five_columns_to_its_rider() {
    let fixture = field("donkey_menu_open");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );
    let (player, packets) = spawn_player(world, "Rider", on_floor(0, 2));
    let (stranger, stranger_packets) = spawn_player(world, "Stranger", on_floor(1, 2));
    tame(donkey.as_ref());
    donkey.set_chest(true);
    donkey.create_inventory();
    ride(&player, &shared(&donkey));

    player.handle_player_command(SPlayerCommand {
        entity_id: player.id(),
        action: PlayerCommandAction::OpenVehicleInventory,
        data: 0,
    });
    let screens = packet_bodies(&packets, C_MOUNT_SCREEN_OPEN);
    assert_eq!(screens.len(), 1, "the inventory key opens the ridden mount");
    assert_eq!(screens[0][1..], mount_screen(0, 5, donkey.id())[1..]);

    stranger.set_crouching(true);
    interact(&stranger, donkey.as_ref());
    assert!(
        packet_bodies(&stranger_packets, C_MOUNT_SCREEN_OPEN).is_empty(),
        "only the rider opens a ridden mount"
    );
}

#[test]
fn untamed_horses_keep_their_inventory_shut() {
    let fixture = field("horse_menu_untamed");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, packets) = spawn_player(world, "Keeper", on_floor(0, 2));
    ride(&player, &shared(&horse));

    player.handle_player_command(SPlayerCommand {
        entity_id: player.id(),
        action: PlayerCommandAction::OpenVehicleInventory,
        data: 0,
    });

    assert!(packet_bodies(&packets, C_MOUNT_SCREEN_OPEN).is_empty());
}

#[test]
fn shift_clicking_fills_the_armor_then_saddle_slots_and_back() {
    let fixture = field("horse_menu_quick_move");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(horse.as_ref());
    {
        let mut inventory = player.inventory.lock();
        inventory.set_item(0, ItemStack::new(&vanilla_items::SADDLE));
        inventory.set_item(1, ItemStack::new(&vanilla_items::GOLDEN_HORSE_ARMOR));
        inventory.set_item(2, ItemStack::new(&vanilla_items::WHITE_CARPET));
    }
    let mut menu = menu_for(&player, &shared(&horse));
    assert_eq!(
        menu.behavior().slots().len(),
        2 + PLAYER_SLOTS,
        "no chest, no chest slots"
    );
    let hotbar = |index: usize| 2 + 27 + index;

    quick_move(&mut menu, &player, hotbar(1));
    assert!(horse.is_wearing_body_armor());
    quick_move(&mut menu, &player, hotbar(0));
    assert!(horse.is_saddled());
    assert_eq!(horse.equipment_drop_chance(EquipmentSlot::Saddle), 2.0);
    assert!(
        horse.is_persistence_required(),
        "a saddled horse no longer despawns"
    );

    quick_move(&mut menu, &player, hotbar(2));
    assert!(
        horse
            .living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::Body)
            .is(&vanilla_items::GOLDEN_HORSE_ARMOR),
        "a horse does not wear llama carpets; the carpet moves to the main inventory"
    );
    assert!(player.inventory.lock().get_item(2).is_empty());

    quick_move(&mut menu, &player, SLOT_SADDLE);
    assert!(!horse.is_saddled());
    quick_move(&mut menu, &player, SLOT_BODY_ARMOR);
    assert!(!horse.is_wearing_body_armor());
    let inventory = player.inventory.lock();
    let mut items: Vec<_> = (0..36)
        .map(|slot| inventory.get_item(slot).item().key.clone())
        .filter(|key| key != &vanilla_items::AIR.key)
        .collect();
    items.sort();
    let mut expected = vec![
        vanilla_items::SADDLE.key.clone(),
        vanilla_items::GOLDEN_HORSE_ARMOR.key.clone(),
        vanilla_items::WHITE_CARPET.key.clone(),
    ];
    expected.sort();
    assert_eq!(items, expected);
}

#[test]
fn a_donkeys_chest_slots_hold_cargo_until_the_chest_comes_off() {
    let fixture = field("donkey_menu_cargo");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 1));
    tame(donkey.as_ref());
    donkey.set_chest(true);
    donkey.create_inventory();
    player
        .inventory
        .lock()
        .set_item(0, ItemStack::with_count(&vanilla_items::COBBLESTONE, 64));
    let mut menu = menu_for(&player, &shared(&donkey));
    assert_eq!(menu.behavior().slots().len(), 2 + 15 + PLAYER_SLOTS);

    quick_move(&mut menu, &player, 2 + 15 + 27);
    assert_eq!(donkey.inventory().lock().get_item(0).count(), 64);
    assert!(menu.still_valid(&player));

    donkey.set_chest(false);
    donkey.create_inventory();
    assert!(
        !menu.still_valid(&player),
        "a replaced inventory closes the menu"
    );
}

#[test]
fn the_menu_closes_when_the_mount_dies_or_is_left_behind() {
    let fixture = field("horse_menu_valid");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 1));
    tame(horse.as_ref());
    let menu = menu_for(&player, &shared(&horse));
    assert!(menu.still_valid(&player));

    assert!(player.try_set_position(on_floor(12, 0)).is_ok());
    assert!(
        !menu.still_valid(&player),
        "eight blocks past reach is too far"
    );
    assert!(player.try_set_position(on_floor(0, 1)).is_ok());
    horse.set_health(0.0);
    assert!(!menu.still_valid(&player));
}
