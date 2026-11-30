//! Milking, feeding and the screaming offspring roll.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;
use steel_utils::random::Random;
use steel_utils::types::{GameType, InteractionHand};

use super::{field, held, hold, on_floor, spawn_goat, spawn_player};
use crate::behavior::InteractionResult;
use crate::entity::entities::GoatEntity;
use crate::entity::{AgeableMob, Animal, Mob};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::test_support::legacy_random_where;

const BABY_AGE: i32 = -24_000;
/// Vanilla `GOAT_SCREAMING_CHANCE`.
const GOAT_SCREAMING_CHANCE: f64 = 0.02;

fn milk_buckets(player: &Player) -> i32 {
    let inventory = player.inventory.lock();
    (0..inventory.get_container_size())
        .map(|slot| inventory.get_item(slot))
        .filter(|item| item.is(&vanilla_items::MILK_BUCKET))
        .map(ItemStack::count)
        .sum()
}

#[test]
fn a_bucket_milks_an_adult_goat() {
    let fixture = field("goat_milking");
    let world = &fixture.world;
    let player = spawn_player(world, "Milker", on_floor(6.5, 4.5));
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    hold(&player, ItemStack::new(&vanilla_items::BUCKET));

    assert_eq!(
        goat.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(held(&player).is(&vanilla_items::MILK_BUCKET));
}

#[test]
fn milking_from_a_stack_keeps_the_other_buckets() {
    let fixture = field("goat_milking_stack");
    let world = &fixture.world;
    let player = spawn_player(world, "Milker", on_floor(6.5, 4.5));
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    hold(&player, ItemStack::with_count(&vanilla_items::BUCKET, 3));

    assert_eq!(
        goat.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(held(&player).is(&vanilla_items::BUCKET));
    assert_eq!(held(&player).count(), 2);
    assert_eq!(milk_buckets(&player), 1);
}

#[test]
fn kids_cannot_be_milked() {
    let fixture = field("goat_milking_kid");
    let world = &fixture.world;
    let player = spawn_player(world, "Milker", on_floor(6.5, 4.5));
    let kid = spawn_goat(world, on_floor(4.5, 4.5));
    AgeableMob::set_age(kid.as_ref(), BABY_AGE);
    hold(&player, ItemStack::new(&vanilla_items::BUCKET));

    assert_eq!(
        kid.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );
    assert!(held(&player).is(&vanilla_items::BUCKET));
}

#[test]
fn wheat_makes_goats_fall_in_love() {
    let fixture = field("goat_feeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Keeper", on_floor(6.5, 4.5));
    let goat = spawn_goat(world, on_floor(4.5, 4.5));

    hold(&player, ItemStack::new(&vanilla_items::SPIDER_EYE));
    assert_eq!(
        goat.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );
    hold(&player, ItemStack::with_count(&vanilla_items::WHEAT, 2));
    assert_eq!(
        goat.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::SuccessServer
    );
    assert!(goat.is_in_love());
    assert_eq!(held(&player).count(), 1);
}

#[test]
fn kids_inherit_screaming_from_a_random_parent_or_rarely_scream_anyway() {
    // Vanilla draws which parent counts, then the rare screaming roll only if needed.
    let picks_self = || legacy_random_where(Random::next_bool);
    let picks_partner = || legacy_random_where(|random| !random.next_bool());
    let picks_partner_then_screams = || {
        legacy_random_where(|random| {
            !random.next_bool() && random.next_f64() < GOAT_SCREAMING_CHANCE
        })
    };
    let picks_self_without_scream = || {
        legacy_random_where(|random| {
            random.next_bool() && random.next_f64() >= GOAT_SCREAMING_CHANCE
        })
    };

    assert!(GoatEntity::baby_is_screaming(
        true,
        false,
        &mut picks_self()
    ));
    assert!(GoatEntity::baby_is_screaming(
        false,
        true,
        &mut picks_partner()
    ));
    assert!(!GoatEntity::baby_is_screaming(
        false,
        true,
        &mut picks_self_without_scream()
    ));
    assert!(GoatEntity::baby_is_screaming(
        false,
        false,
        &mut picks_partner_then_screams()
    ));
    assert!(!GoatEntity::baby_is_screaming(
        true,
        false,
        &mut legacy_random_where(
            |random| !random.next_bool() && random.next_f64() >= GOAT_SCREAMING_CHANCE
        )
    ));
}

#[test]
fn a_milked_creative_player_keeps_the_bucket() {
    let fixture = field("goat_milking_creative");
    let world = &fixture.world;
    let player = spawn_player(world, "Builder", on_floor(6.5, 4.5));
    player.restore_game_modes(GameType::Creative, None);
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    hold(&player, ItemStack::new(&vanilla_items::BUCKET));

    assert_eq!(
        goat.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(held(&player).is(&vanilla_items::BUCKET));
    assert_eq!(milk_buckets(&player), 1);
}
