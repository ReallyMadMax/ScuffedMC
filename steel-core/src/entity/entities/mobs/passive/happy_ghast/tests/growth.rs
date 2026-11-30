use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;
use steel_utils::types::InteractionHand;

use super::{
    ADULT_GOAL_PRIORITIES, SKY, goal_priorities, hold, interact, is_baby, sky, spawn_ghast,
    spawn_player,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::{AgeableMob, Animal, Entity, Mob};

const BABY_START_AGE: i32 = -24_000;
/// Vanilla `getSpeedUpSecondsWhenFeeding`: a tenth of the remaining growth, in ticks.
const FED_GROWTH_TICKS: i32 = 2_400;
/// A ghastling is 0.2375 of an adult's four blocks.
const BABY_WIDTH: f32 = 0.95;
const ADULT_WIDTH: f32 = 4.0;

#[test]
fn ghastlings_fly_with_a_brain_and_grow_into_adults_with_goals() {
    let fixture = sky("happy_ghast_growth");
    let ghast = spawn_ghast(&fixture.world, SKY, true);

    assert!(is_baby(&ghast));
    assert!(
        goal_priorities(&ghast).is_empty(),
        "ghastlings have no goals"
    );
    assert_eq!(
        ghast.mob_base().navigation().lock().navigation_type(),
        NavigationType::BabyFlying
    );
    assert!((ghast.base().dimensions().width - BABY_WIDTH).abs() < 1.0e-6);

    ghast.set_age(-1);
    ghast.tick_ageable_mob();

    assert!(!is_baby(&ghast));
    assert_eq!(goal_priorities(&ghast), ADULT_GOAL_PRIORITIES);
    assert_eq!(
        ghast.mob_base().navigation().lock().navigation_type(),
        NavigationType::Ground
    );
    assert_eq!(ghast.base().dimensions().width, ADULT_WIDTH);
}

#[test]
fn snowballs_speed_up_a_ghastling_but_not_an_adult() {
    let fixture = sky("happy_ghast_snowball");
    let world = &fixture.world;
    let ghastling = spawn_ghast(world, SKY, true);
    let player = spawn_player(world, "Feeder", SKY);
    hold(&player, ItemStack::with_count(&vanilla_items::SNOWBALL, 2));

    assert!(interact(&player, &ghastling).consumes_action());

    assert_eq!(ghastling.get_age(), BABY_START_AGE + FED_GROWTH_TICKS);
    assert_eq!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .count(),
        1,
        "feeding uses up a snowball"
    );

    let adult = spawn_ghast(world, SKY, false);
    assert_eq!(interact(&player, &adult), InteractionResult::Pass);
    assert_eq!(adult.get_age(), 0);
    assert!(!adult.is_in_love(), "happy ghasts never fall in love");
}
