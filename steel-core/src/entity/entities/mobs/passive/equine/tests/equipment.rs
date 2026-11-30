//! Saddles, horse armor and chests.

use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_attributes, vanilla_entities, vanilla_items};

use super::super::{DonkeyEntity, HorseEntity, MuleEntity};
use super::{field, held, hold, interact, on_floor, ride, shared, spawn, spawn_player, tame, tick};
use crate::entity::entities::ItemEntity;
use crate::entity::{AbstractChestedHorse, AbstractHorse, AgeableMob, Entity, LivingEntity, Mob};
use crate::inventory::container::Container;
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::dropped_items;
use steel_utils::Downcast as _;

fn equipped(mob: &dyn LivingEntity, slot: EquipmentSlot) -> ItemStack {
    mob.living_base().equipment().lock().get_ref(slot).clone()
}

#[test]
fn a_tamed_horse_takes_a_saddle_and_its_rider_steers_it() {
    let fixture = field("horse_saddle");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));

    assert!(interact(&player, horse.as_ref()).consumes_action());
    assert!(horse.is_saddled());
    assert!(held(&player).is_empty());
    assert!(!player.is_passenger(), "saddling does not mount");

    assert!(interact(&player, horse.as_ref()).consumes_action());
    assert_eq!(
        horse.controlling_passenger().map(|rider| rider.id()),
        Some(player.id())
    );
}

#[test]
fn without_a_saddle_the_rider_does_not_steer() {
    let fixture = field("horse_no_saddle");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    ride(&player, &shared(&horse));

    assert!(horse.controlling_passenger().is_none());
}

#[test]
fn tamed_horses_wear_horse_armor_that_protects_them() {
    let fixture = field("horse_armor");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND_HORSE_ARMOR));

    assert!(interact(&player, horse.as_ref()).consumes_action());
    assert!(equipped(horse.as_ref(), EquipmentSlot::Body).is(&vanilla_items::DIAMOND_HORSE_ARMOR));
    assert!(!player.is_passenger(), "armoring does not mount");
    assert_eq!(
        horse.equipment_drop_chance(EquipmentSlot::Body),
        2.0,
        "armor is a guaranteed drop"
    );

    tick(world, &[shared(&horse)]);
    assert_eq!(
        horse
            .attributes()
            .lock()
            .get_value(vanilla_attributes::ARMOR),
        Some(11.0),
        "diamond horse armor gives eleven armor points"
    );
}

/// Vanilla `Horse.canUseSlot` allows every slot, so a tamed foal's empty interaction
/// falls through to the held saddle's own equip, while horse armor (not equipped on
/// interaction) stays in hand.
#[test]
fn tamed_foals_take_saddles_but_not_armor_and_carry_no_one() {
    let fixture = field("horse_baby_saddle");
    let world = &fixture.world;
    let foal = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    foal.set_tamed(true);
    foal.set_age(-24_000);

    hold(&player, ItemStack::new(&vanilla_items::IRON_HORSE_ARMOR));
    interact(&player, foal.as_ref());
    assert!(held(&player).is(&vanilla_items::IRON_HORSE_ARMOR));
    assert!(!foal.is_wearing_body_armor());

    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    interact(&player, foal.as_ref());
    assert!(foal.is_saddled());
    hold(&player, ItemStack::empty());
    interact(&player, foal.as_ref());
    assert!(!player.is_passenger(), "foals cannot be ridden");
}

#[test]
fn donkeys_take_chests_but_not_horse_armor() {
    let fixture = field("donkey_chest");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(donkey.as_ref());

    hold(&player, ItemStack::new(&vanilla_items::IRON_HORSE_ARMOR));
    interact(&player, donkey.as_ref());
    assert!(!donkey.is_wearing_body_armor());
    player.stop_riding();

    assert_eq!(donkey.inventory_size(), 0);
    hold(&player, ItemStack::with_count(&vanilla_items::CHEST, 2));
    assert!(interact(&player, donkey.as_ref()).consumes_action());
    assert!(donkey.has_chest());
    assert_eq!(held(&player).count(), 1, "one chest is used");
    assert_eq!(
        donkey.inventory_size(),
        15,
        "a chest adds five columns of three rows"
    );

    interact(&player, donkey.as_ref());
    assert_eq!(held(&player).count(), 1, "a donkey carries one chest");
}

#[test]
fn untamed_donkeys_refuse_chests() {
    let fixture = field("donkey_untamed_chest");
    let world = &fixture.world;
    let mule = spawn(
        world,
        MuleEntity::new,
        &vanilla_entities::MULE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    hold(&player, ItemStack::new(&vanilla_items::CHEST));

    assert!(interact(&player, mule.as_ref()).consumes_action());
    assert!(!mule.has_chest());
    assert!(mule.is_standing(), "it rears instead");
}

#[test]
fn a_dying_donkey_drops_its_chest_and_cargo() {
    let fixture = field("donkey_drops");
    let world = &fixture.world;
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(0, 0),
    );
    tame(donkey.as_ref());
    donkey.set_chest(true);
    donkey.create_inventory();
    donkey
        .inventory()
        .lock()
        .set_item(4, ItemStack::with_count(&vanilla_items::DIAMOND, 3));

    donkey.drop_equipment();

    let names: Vec<_> = dropped_items(world, donkey.position())
        .iter()
        .filter_map(|item| {
            item.downcast_ref::<ItemEntity>()
                .map(|item| item.get_item().item().key.clone())
        })
        .collect();
    assert!(names.contains(&vanilla_items::CHEST.key));
    assert!(names.contains(&vanilla_items::DIAMOND.key));
    assert!(!donkey.has_chest());
}
