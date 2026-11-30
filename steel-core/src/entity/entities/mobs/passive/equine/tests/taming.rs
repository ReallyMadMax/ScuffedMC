//! Taming by riding (vanilla `RunAroundLikeCrazyGoal`) and temper.

use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};

use super::super::HorseEntity;
use super::{field, held, hold, interact, on_floor, ride, shared, spawn, spawn_player, tick_until};
use crate::entity::{AbstractHorse, Entity, Mob, OwnableEntity};

/// Generous: the goal decides one time in 25 of its ticks.
const TAMING_TICKS: usize = 4000;

#[test]
fn a_rider_with_full_temper_tames_the_horse_and_becomes_its_owner() {
    let fixture = field("horse_tame_by_riding");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    horse.set_temper(horse.max_temper());
    ride(&player, &shared(&horse));

    assert!(
        tick_until(world, &[shared(&horse)], TAMING_TICKS, || horse.is_tamed()),
        "a horse at its maximum temper accepts its rider"
    );
    assert_eq!(
        horse.owner_reference().map(|owner| owner.uuid()),
        Some(player.uuid())
    );
    assert!(player.is_passenger(), "the new owner stays mounted");
}

#[test]
fn a_rider_without_temper_is_bucked_off_and_leaves_some() {
    let fixture = field("horse_buck_off");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    ride(&player, &shared(&horse));

    assert!(
        tick_until(world, &[shared(&horse)], TAMING_TICKS, || !player
            .is_passenger()),
        "an untamed horse throws a rider it never accepts"
    );
    assert!(!horse.is_tamed());
    assert_eq!(horse.temper(), 5, "each throw adds five temper");
    assert!(horse.is_standing(), "it rears as it throws the rider");
}

#[test]
fn tamed_horses_carry_their_riders_calmly() {
    let fixture = field("horse_tamed_ride");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    horse.set_tamed(true);
    ride(&player, &shared(&horse));

    assert!(
        !tick_until(world, &[shared(&horse)], 400, || !player.is_passenger()),
        "a tamed horse never throws its rider"
    );
}

#[test]
fn untamed_horses_rear_at_players_holding_anything_but_food() {
    let fixture = field("horse_make_mad");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));

    assert!(interact(&player, horse.as_ref()).consumes_action());

    assert!(horse.is_standing());
    assert!(!horse.is_saddled(), "an untamed horse refuses the saddle");
    assert!(held(&player).is(&vanilla_items::SADDLE));
    assert!(!player.is_passenger());
}

#[test]
fn an_empty_hand_mounts_an_untamed_horse() {
    let fixture = field("horse_mount_untamed");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));

    assert!(interact(&player, horse.as_ref()).consumes_action());

    assert_eq!(
        player.vehicle().map(|vehicle| vehicle.id()),
        Some(horse.id())
    );
    assert_eq!(
        player.rotation(),
        horse.rotation(),
        "the rider faces the horse's way"
    );
}

#[test]
fn temper_stays_between_zero_and_the_maximum() {
    let fixture = field("horse_temper_bounds");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );

    assert_eq!(horse.modify_temper(250), 100);
    assert_eq!(horse.modify_temper(-300), 0);
}

#[test]
fn a_tamed_horse_belongs_to_its_tamer() {
    let fixture = field("horse_ownable");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Tamer", on_floor(0, 2));

    assert!(horse.tame_with_name(&player));
    let owner = horse.as_ownable_entity().and_then(OwnableEntity::owner);
    assert_eq!(owner.map(|owner| owner.id()), Some(player.id()));
}
