//! Feeding dolphins raw fish.

use std::io::Cursor;

use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;
use steel_utils::types::InteractionHand;

use super::{IN_WATER, ON_LAND, dolphin, pool, spawn_player};
use crate::behavior::InteractionResult;
use crate::entity::{AgeableMob, Entity as _, EntitySpawnReason, Mob};
use crate::player::Player;

/// Vanilla `AgeableMob.getSpeedUpSecondsWhenFeeding`: a tenth of the seconds left.
const BABY_AGE: i32 = -24_000;

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held_count(player: &Player) -> i32 {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .count()
}

#[test]
fn a_fed_adult_dolphin_wants_to_show_off_treasure() {
    let fixture = pool("dolphin_fed_adult");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::with_count(&vanilla_items::COD, 3));
    assert!(!dolphin.got_fish());

    assert_eq!(
        dolphin.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(dolphin.got_fish());
    assert_eq!(held_count(&player), 2, "the fish is eaten");
}

#[test]
fn a_fed_baby_dolphin_grows_instead() {
    let fixture = pool("dolphin_fed_baby");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_age(BABY_AGE);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::SALMON));

    assert_eq!(
        dolphin.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(
        !dolphin.got_fish(),
        "babies grow rather than lead to treasure"
    );
    // `ageUp(getSpeedUpSecondsWhenFeeding(-age), true)`: 120 seconds, 2400 ticks.
    assert_eq!(dolphin.get_age(), BABY_AGE + 2_400);
    assert_eq!(held_count(&player), 0);
}

#[test]
fn dolphins_only_eat_fish() {
    let fixture = pool("dolphin_not_fish");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::BREAD));

    assert_ne!(
        dolphin.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(!dolphin.got_fish());
    assert_eq!(held_count(&player), 1);
}

#[test]
fn a_dolphin_saves_whether_it_was_fed_but_not_its_treasure() {
    let fixture = pool("dolphin_saving");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_got_fish(true);
    dolphin.set_moistness_level(1234);
    dolphin.set_age(BABY_AGE);

    let mut nbt = NbtCompound::new();
    dolphin.save_additional(&mut nbt);
    assert_eq!(nbt.byte("GotFish"), Some(1));
    assert_eq!(nbt.int("Moistness"), Some(1234));
    assert_eq!(nbt.int("Age"), Some(BABY_AGE));
    assert!(
        !nbt.contains("TreasurePosX"),
        "vanilla 26.3 keeps the treasure position in memory only"
    );

    let loaded = super::dolphin(world, IN_WATER);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice()))
        .unwrap_or_else(|error| panic!("saved nbt reads back: {error}"));
    loaded.load_additional((&borrowed).into());
    assert!(loaded.got_fish());
    assert_eq!(loaded.moistness_level(), 1234);
    assert!(loaded.is_baby());
}

#[test]
fn spawned_dolphins_fill_their_lungs_and_babies_do_not_fight() {
    let fixture = pool("dolphin_spawned");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_air_supply(10);
    let difficulty = world.get_current_difficulty_at(dolphin.block_position());

    let _ = dolphin.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert_eq!(dolphin.air_supply(), 4800);

    let target = super::dolphin(world, IN_WATER);
    assert!(Mob::can_attack(dolphin.as_ref(), target.as_ref()));
    dolphin.set_age(BABY_AGE);
    assert!(
        !Mob::can_attack(dolphin.as_ref(), target.as_ref()),
        "babies do not attack"
    );
}
