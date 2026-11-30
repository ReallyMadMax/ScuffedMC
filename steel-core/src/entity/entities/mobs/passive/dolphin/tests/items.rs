//! Dolphins pick up floating items and toss them about.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;
use steel_utils::Downcast as _;

use super::{IN_WATER, dolphin, pool, tick};
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity as _, Mob};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::dropped_items;

/// Vanilla `Dolphin.ItemGoal.drop`: a tossed item cannot be picked up for this long.
const TOSS_PICKUP_DELAY: i32 = 40;
/// Ticks within which the play goal runs.
const PLAY_TICKS: usize = 6;

#[test]
fn a_dolphin_tosses_what_it_holds_out_of_reach_for_a_while() {
    let fixture = pool("dolphin_tosses_items");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::KELP),
    );

    for _ in 0..PLAY_TICKS {
        tick(world, &dolphin);
        if dolphin
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is_empty()
        {
            break;
        }
    }

    assert!(
        dolphin
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is_empty()
    );
    let items = dropped_items(world, dolphin.position());
    let [tossed] = items.as_slice() else {
        panic!("one item is tossed, found {}", items.len());
    };
    let Some(tossed) = tossed.downcast_ref::<ItemEntity>() else {
        panic!("an item entity");
    };
    assert!(tossed.get_item().is(&vanilla_items::KELP));
    assert!(
        tossed.has_pickup_delay(),
        "the toss sets a {TOSS_PICKUP_DELAY}-tick pickup delay"
    );
    assert_eq!(tossed.get_thrower(), Some(dolphin.uuid()));
}

#[test]
fn a_dolphin_takes_an_item_floating_by_into_its_mouth() {
    let fixture = pool("dolphin_takes_items");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    assert!(dolphin.can_pick_up_loot());
    let Some(item) = world.spawn_item(dolphin.position(), ItemStack::new(&vanilla_items::KELP))
    else {
        panic!("the item spawns");
    };
    item.set_no_pickup_delay();

    tick(world, &dolphin);

    assert!(
        dolphin
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::KELP)
    );
    assert!(item.is_removed());
}

#[test]
fn a_dolphin_with_its_mouth_full_takes_nothing_more() {
    let fixture = pool("dolphin_mouth_full");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::KELP),
    );
    let Some(item) = world.spawn_item(dolphin.position(), ItemStack::new(&vanilla_items::COD))
    else {
        panic!("the item spawns");
    };

    dolphin.pick_up_item(world, &item);

    assert!(!item.is_removed());
    assert!(
        dolphin
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::KELP)
    );
}
