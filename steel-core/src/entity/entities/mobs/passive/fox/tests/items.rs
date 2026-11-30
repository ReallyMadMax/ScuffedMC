//! The fox's mouth: picking items up, swapping trinkets for food, eating and dropping.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_biomes, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::Downcast as _;

use super::{fox, meadow, on_floor, shared, tick, tick_until};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{FoxEntity, ItemEntity};
use crate::entity::{Entity, LivingEntity, PathfinderMob, next_entity_id};
use crate::test_support::dropped_items;
use crate::world::World;

/// Vanilla `Fox.aiStep`: a fox eats what it holds once this many ticks passed since it
/// last ate or picked something up.
const MIN_TICKS_BEFORE_EAT: i32 = 600;
const PICKUP_TICKS: usize = 40;
/// Low enough that the fall does no harm.
const DROP_HEIGHT: f64 = 3.0;

fn drop_item(world: &Arc<World>, fox: &FoxEntity, item: ItemRef, count: i32) -> Arc<ItemEntity> {
    let item_entity = Arc::new(ItemEntity::with_item(
        &vanilla_entities::ITEM,
        next_entity_id(),
        fox.position(),
        ItemStack::with_count(item, count),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ItemEntity>::clone(&item_entity))
        .expect("the item attaches to the loaded chunk");
    item_entity
}

fn holds(fox: &FoxEntity, item: ItemRef) -> bool {
    let mouth = fox.mouth_item();
    mouth.is(item) && mouth.count() == 1
}

/// The dropped `item` stacks around `fox`.
fn items_of(world: &World, fox: &FoxEntity, item: ItemRef) -> Vec<ItemStack> {
    dropped_items(world, fox.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .filter(|item_entity| !item_entity.is_removed())
        .map(ItemEntity::get_item)
        .filter(|stack| stack.is(item))
        .collect()
}

/// Whether a dropped `item` around `fox` can't be picked up yet.
fn has_delayed_drop(world: &World, fox: &FoxEntity, item: ItemRef) -> bool {
    dropped_items(world, fox.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .any(|item_entity| item_entity.get_item().is(item) && item_entity.has_pickup_delay())
}

#[test]
fn a_fox_picks_up_one_of_a_stack_and_leaves_the_rest() {
    let fixture = meadow("fox_picks_up", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    let stack = drop_item(world, &fox, &vanilla_items::EMERALD, 5);

    assert!(tick_until(world, &[shared(&fox)], PICKUP_TICKS, || holds(
        &fox,
        &vanilla_items::EMERALD
    )));

    assert!(stack.is_removed(), "the picked stack is gone");
    let rest = items_of(world, &fox, &vanilla_items::EMERALD);
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].count(), 4, "the rest drops anew");
    assert_eq!(fox.ticks_since_eaten(), 0);
}

#[test]
fn a_fox_swaps_a_trinket_for_food_and_spits_the_trinket_out() {
    let fixture = meadow("fox_swaps_for_food", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.set_mouth_item(ItemStack::new(&vanilla_items::EMERALD));
    tick(world, &[shared(&fox)]);
    let _berries = drop_item(world, &fox, &vanilla_items::SWEET_BERRIES, 1);

    assert!(tick_until(world, &[shared(&fox)], PICKUP_TICKS, || holds(
        &fox,
        &vanilla_items::SWEET_BERRIES
    )));

    assert_eq!(
        items_of(world, &fox, &vanilla_items::EMERALD).len(),
        1,
        "the emerald was spat out"
    );
    assert!(has_delayed_drop(world, &fox, &vanilla_items::EMERALD));
}

#[test]
fn a_fox_holding_food_keeps_it_over_other_food_and_trinkets() {
    let fixture = meadow("fox_keeps_food", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.set_mouth_item(ItemStack::new(&vanilla_items::SWEET_BERRIES));
    tick(world, &[shared(&fox)]);
    let glow_berries = drop_item(world, &fox, &vanilla_items::GLOW_BERRIES, 1);
    let emerald = drop_item(world, &fox, &vanilla_items::EMERALD, 1);

    for _ in 0..PICKUP_TICKS {
        tick(world, &[shared(&fox)]);
    }

    assert!(holds(&fox, &vanilla_items::SWEET_BERRIES));
    assert!(!glow_berries.is_removed() && !emerald.is_removed());
}

#[test]
fn a_fox_eats_the_food_it_holds_once_it_has_waited_long_enough() {
    let fixture = meadow("fox_eats", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.set_mouth_item(ItemStack::new(&vanilla_items::SWEET_BERRIES));
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    fox.set_ticks_since_eaten(MIN_TICKS_BEFORE_EAT - 5);

    assert!(tick_until(world, &[shared(&fox)], 20, || fox
        .mouth_item()
        .is_empty()));
    assert_eq!(fox.ticks_since_eaten(), 0);
}

#[test]
fn a_fox_waits_until_it_lands_to_eat() {
    let fixture = meadow("fox_eats_on_the_ground", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0) + DVec3::new(0.0, DROP_HEIGHT, 0.0));
    fox.remove_free_will();
    fox.set_mouth_item(ItemStack::new(&vanilla_items::SWEET_BERRIES));
    fox.set_ticks_since_eaten(MIN_TICKS_BEFORE_EAT * 2);
    let mut ate_in_the_air = false;

    assert!(
        tick_until(world, &[shared(&fox)], PICKUP_TICKS, || {
            ate_in_the_air |= !fox.on_ground() && fox.mouth_item().is_empty();
            fox.mouth_item().is_empty()
        }),
        "the fox ate once down"
    );
    assert!(!ate_in_the_air);
}

#[test]
fn a_fox_never_eats_a_trinket() {
    let fixture = meadow("fox_keeps_trinket", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.set_mouth_item(ItemStack::new(&vanilla_items::EMERALD));
    fox.set_ticks_since_eaten(MIN_TICKS_BEFORE_EAT * 2);

    for _ in 0..PICKUP_TICKS {
        tick(world, &[shared(&fox)]);
    }

    assert!(holds(&fox, &vanilla_items::EMERALD));
}

#[test]
fn a_fox_eating_chorus_fruit_teleports_away() {
    let fixture = meadow("fox_eats_chorus_fruit", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    // Without goals, only the teleport moves the fox.
    fox.remove_free_will();
    fox.set_mouth_item(ItemStack::new(&vanilla_items::CHORUS_FRUIT));
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    let before = fox.position();
    fox.set_ticks_since_eaten(MIN_TICKS_BEFORE_EAT);

    assert!(tick_until(world, &[shared(&fox)], 20, || fox
        .mouth_item()
        .is_empty()));
    assert_ne!(fox.position(), before, "the fox teleported");
}

#[test]
fn a_dead_fox_drops_what_it_carried() {
    let fixture = meadow("fox_death_drop", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.set_mouth_item(ItemStack::new(&vanilla_items::EMERALD));

    assert!(fox.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC_KILL),
        f32::MAX
    ));

    assert!(fox.mouth_item().is_empty());
    assert_eq!(items_of(world, &fox, &vanilla_items::EMERALD).len(), 1);
}
