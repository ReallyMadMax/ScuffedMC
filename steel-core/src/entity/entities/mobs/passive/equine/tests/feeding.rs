//! Feeding (vanilla `handleEating`), grazing and rearing.

use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_damage_types, vanilla_entities, vanilla_items};

use super::super::HorseEntity;
use super::{
    field, held, hold, interact, on_floor, shared, spawn, spawn_player, tame, tick, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::{AbstractHorse, AgeableMob, Animal, Entity, LivingEntity};

/// Vanilla `AgeableMob.BABY_START_AGE`.
const BABY_START_AGE: i32 = -24_000;

#[test]
fn wheat_heals_and_tempers_an_untamed_horse() {
    let fixture = field("horse_feed_wheat");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    horse.set_health(10.0);
    hold(&player, ItemStack::with_count(&vanilla_items::WHEAT, 2));

    assert_eq!(
        interact(&player, horse.as_ref()),
        InteractionResult::SuccessServer
    );

    assert_eq!(horse.get_health(), 12.0);
    assert_eq!(horse.temper(), 3);
    assert_eq!(held(&player).count(), 1);
    assert!(horse.is_mouth_open(), "eating opens the mouth");
    assert!(!player.is_passenger(), "feeding does not mount");
}

#[test]
fn a_full_tamed_horse_refuses_plain_food() {
    let fixture = field("horse_feed_full");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(horse.as_ref());
    hold(&player, ItemStack::new(&vanilla_items::APPLE));

    interact(&player, horse.as_ref());

    assert_eq!(
        held(&player).count(),
        1,
        "a full tamed adult has no use for an apple"
    );
    assert_eq!(horse.temper(), 0);
}

#[test]
fn golden_carrots_put_tamed_adults_in_love_once() {
    let fixture = field("horse_feed_golden_carrot");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let untamed = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(4, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(horse.as_ref());
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::GOLDEN_CARROT, 3),
    );

    interact(&player, horse.as_ref());
    assert!(horse.is_in_love());
    assert_eq!(horse.temper(), 5, "a used carrot tempers too");
    assert_eq!(held(&player).count(), 2);

    interact(&player, horse.as_ref());
    assert_eq!(
        held(&player).count(),
        2,
        "a horse already in love wants no more"
    );

    untamed.set_health(untamed.get_max_health());
    interact(&player, untamed.as_ref());
    assert!(!untamed.is_in_love(), "untamed horses never fall in love");
    assert_eq!(untamed.temper(), 5);
}

#[test]
fn hay_bales_grow_foals_and_heal_without_temper() {
    let fixture = field("horse_feed_hay");
    let world = &fixture.world;
    let foal = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    foal.set_age(BABY_START_AGE);
    foal.set_health(1.0);
    hold(&player, ItemStack::new(&vanilla_items::HAY_BLOCK));

    assert!(interact(&player, foal.as_ref()).consumes_action());

    assert_eq!(
        foal.get_age(),
        BABY_START_AGE + 180 * 20,
        "a bale is three minutes of growth"
    );
    assert_eq!(foal.get_health(), 21.0);
    assert_eq!(foal.temper(), 0, "hay gives no temper");
    assert!(held(&player).is_empty());
}

#[test]
fn horses_graze_on_grass_and_stand_still_meanwhile() {
    let fixture = field("horse_graze");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let mobs = [shared(&horse)];

    assert!(
        tick_until(world, &mobs, 40_000, || horse.is_eating()),
        "an idle horse on grass starts grazing"
    );
    assert!(horse.is_immobile());
    assert!(
        tick_until(world, &mobs, 60, || !horse.is_eating()),
        "grazing lasts fifty ticks"
    );
}

#[test]
fn hurt_horses_sometimes_rear_and_the_rear_wears_off() {
    let fixture = field("horse_hurt_rear");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let mobs = [shared(&horse)];

    let mut reared = false;
    for _ in 0..64 {
        horse.living_base().set_invulnerable_time(0);
        assert!(horse.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            0.1
        ));
        if horse.is_standing() {
            reared = true;
            break;
        }
    }
    assert!(reared, "a hurt horse rears one time in three");
    assert!(
        tick_until(world, &mobs, 25, || !horse.is_standing()),
        "a rear lasts twenty ticks"
    );
    tick(world, &mobs);
}
