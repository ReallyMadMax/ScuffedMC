//! Saving and loading (vanilla `addAdditionalSaveData`/`readAdditionalSaveData`).

use steel_registry::item_stack::ItemStack;
use steel_registry::{HorseVariant, vanilla_attributes, vanilla_entities, vanilla_items};

use super::super::{DonkeyEntity, HorseEntity, Markings};
use super::{field, on_floor, reload, save, spawn, spawn_player};
use crate::entity::{
    AbstractChestedHorse, AbstractHorse, Entity, LivingEntity, Mob, OwnableEntity as _,
};
use crate::inventory::container::Container;
use crate::inventory::equipment::EquipmentSlot;

#[test]
fn a_horse_keeps_its_taming_coat_gear_and_rolls() {
    let fixture = field("horse_save");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (owner, _) = spawn_player(world, "Owner", on_floor(0, 2));
    horse.tame_with_name(&owner);
    horse.set_temper(42);
    horse.set_bred(true);
    horse.set_eating(true);
    horse.set_variant_and_markings(HorseVariant::Gray, Markings::BlackDots);
    horse
        .attributes()
        .lock()
        .set_base_value(vanilla_attributes::JUMP_STRENGTH, 0.93);
    horse.living_base().equipment().lock().set(
        EquipmentSlot::Saddle,
        ItemStack::new(&vanilla_items::SADDLE),
    );

    let nbt = save(horse.as_ref());
    assert_eq!(
        nbt.int("Variant"),
        Some(5 | 4 << 8),
        "the coat and markings pack into one int"
    );
    let loaded = reload(world, HorseEntity::new, &vanilla_entities::HORSE, &nbt);

    assert!(loaded.is_tamed() && loaded.is_bred() && loaded.is_eating());
    assert_eq!(loaded.temper(), 42);
    assert_eq!(
        loaded.owner_reference().map(|owner| owner.uuid()),
        Some(owner.uuid())
    );
    assert_eq!(
        (loaded.variant(), loaded.markings()),
        (HorseVariant::Gray, Markings::BlackDots)
    );
    assert!(loaded.is_saddled());
    assert_eq!(
        loaded
            .attributes()
            .lock()
            .get_base_value(vanilla_attributes::JUMP_STRENGTH),
        Some(0.93)
    );
}

#[test]
fn a_donkey_keeps_its_chest_and_cargo_by_slot() {
    let fixture = field("donkey_save");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );
    donkey.set_tamed(true);
    donkey.set_chest(true);
    donkey.create_inventory();
    donkey
        .inventory()
        .lock()
        .set_item(14, ItemStack::with_count(&vanilla_items::EMERALD, 9));

    let loaded = reload(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        &save(donkey.as_ref()),
    );

    assert!(loaded.has_chest());
    assert_eq!(loaded.inventory_size(), 15);
    let inventory = loaded.inventory();
    let item = inventory.lock().get_item(14).clone();
    assert!(item.is(&vanilla_items::EMERALD) && item.count() == 9);
}

#[test]
fn a_donkey_without_a_chest_saves_no_cargo() {
    let fixture = field("donkey_save_no_chest");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );

    let nbt = save(donkey.as_ref());

    assert_eq!(nbt.byte("ChestedHorse"), Some(0));
    assert!(nbt.get("Items").is_none());
    assert!(!donkey.is_persistence_required());
}
