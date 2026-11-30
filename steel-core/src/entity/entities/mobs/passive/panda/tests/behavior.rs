//! Panda moods: sneezing, eating, lying about, rolling and hiding from thunder.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::MOB_DROPS;
use steel_registry::vanilla_items;
use steel_utils::Downcast as _;

use super::super::PandaEntity;
use super::super::gene::Gene;
use super::{field, held, hold, interact, on_floor, spawn_panda, spawn_player, tick, tick_until};
use crate::behavior::InteractionResult;
use crate::entity::entities::ItemEntity;
use crate::entity::leash::Leashable;
use crate::entity::{AgeableMob, Animal, Entity, Mob};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::dropped_items;
use crate::world::World;

/// Vanilla `tick`: a sneeze lasts this long before the panda lets go.
const SNEEZE_TICKS: usize = 21;
/// Vanilla `gameplay/panda_sneeze` gives a slime ball one sneeze in 700; this many
/// sneezes in a row all missing happens once in about a million runs.
const SNEEZES: usize = 10_000;
const BABY_AGE: i32 = -24_000;
/// Vanilla `handleEating` may stop before the bamboo is finished, two times in three,
/// and starts over; this many ticks see about seventy tries.
const EAT_TICKS: usize = 12_000;
const MOOD_TICKS: usize = 4000;
/// Playful pandas roll 60 to 90 times in this many ticks; at the odds of other cubs and
/// adults, about 15.
const ROLL_COUNT_TICKS: usize = 8000;
const MIN_PLAYFUL_ROLLS: usize = 30;
const ADULT_SNEEZE_CHECK_TICKS: usize = 2000;
const IN_LOVE_TIME: i32 = 600;
/// Long enough for a panda standing on an item to have picked it up many times over.
const PICK_UP_CHECK_TICKS: usize = 200;
/// Vanilla `jumpFromGround`'s lift.
const MIN_JUMP_SPEED: f64 = 0.1;

fn slime_balls(world: &World, panda: &PandaEntity) -> i32 {
    dropped_items(world, panda.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .map(ItemEntity::get_item)
        .filter(|stack| stack.is(&vanilla_items::SLIME_BALL))
        .map(|stack| stack.count)
        .sum()
}

#[test]
fn a_sneezing_cub_lets_go_after_a_second_and_makes_adults_jump() {
    let fixture = field("panda_sneeze");
    let world = &fixture.world;
    let cub = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    cub.set_age(BABY_AGE);
    let adult = spawn_panda(world, on_floor(3, 0), Gene::Normal);
    for _ in 0..5 {
        tick(world, &[&adult]);
    }
    assert!(adult.on_ground());
    adult.set_no_ai(true);
    cub.set_no_ai(true);

    cub.sneeze(true);
    let mut jumped = false;
    let done = tick_until(world, &[&cub, &adult], SNEEZE_TICKS + 1, || {
        jumped |= adult.velocity().y > MIN_JUMP_SPEED;
        !cub.is_sneezing()
    });
    assert!(done, "the sneeze ends");
    assert!(jumped, "the sneeze startles the adult into a jump");
    assert_eq!(cub.sneeze_counter(), 0);
}

#[test]
fn sneezes_now_and_then_blow_out_a_slime_ball() {
    let fixture = field("panda_sneeze_slime");
    let world = &fixture.world;
    let cub = spawn_panda(world, on_floor(0, 0), Gene::Weak);
    cub.set_age(BABY_AGE);

    for _ in 0..SNEEZES {
        cub.after_sneeze();
        if slime_balls(world, &cub) > 0 {
            break;
        }
    }
    assert!(slime_balls(world, &cub) > 0, "a slime ball came out");
}

#[test]
fn sneezes_drop_nothing_without_mob_drops() {
    let fixture = field("panda_sneeze_no_drops");
    let world = &fixture.world;
    assert!(world.set_game_rule(&MOB_DROPS, false));
    let cub = spawn_panda(world, on_floor(0, 0), Gene::Weak);
    cub.set_age(BABY_AGE);

    for _ in 0..SNEEZES {
        cub.after_sneeze();
    }
    assert_eq!(slime_balls(world, &cub), 0);
}

#[test]
fn adults_never_sneeze_on_their_own() {
    let fixture = field("panda_adult_sneeze");
    let world = &fixture.world;
    let adult = spawn_panda(world, on_floor(0, 0), Gene::Weak);

    assert!(!tick_until(
        world,
        &[&adult],
        ADULT_SNEEZE_CHECK_TICKS,
        || adult.is_sneezing()
    ));
}

#[test]
fn feeding_bamboo_to_an_adult_makes_it_fall_in_love_then_sit_and_eat() {
    let fixture = field("panda_feed");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let player = spawn_player(world, on_floor(0, 2));
    hold(&player, ItemStack::with_count(&vanilla_items::BAMBOO, 3));

    assert!(interact(&player, &panda).consumes_action());
    assert!(panda.is_in_love());
    assert_eq!(held(&player).count, 2);

    // Already in love, a second stalk is a snack instead.
    assert!(interact(&player, &panda).consumes_action());
    assert!(panda.is_sitting());
    assert!(panda.is_eating());
    assert!(
        panda
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::BAMBOO)
    );
    assert_eq!(held(&player).count, 1);
}

#[test]
fn a_sitting_panda_eats_the_bamboo_it_holds() {
    let fixture = field("panda_eat");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let player = spawn_player(world, on_floor(0, 2));
    panda.set_in_love_time(IN_LOVE_TIME);
    hold(&player, ItemStack::new(&vanilla_items::BAMBOO));
    assert!(interact(&player, &panda).consumes_action());
    // Without its goals, nothing makes it get up and drop the stalk first.
    panda.set_no_ai(true);

    assert!(
        tick_until(world, &[&panda], EAT_TICKS, || panda
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is_empty()),
        "the bamboo is gone"
    );
    assert!(!panda.is_sitting());
    assert!(
        dropped_items(world, panda.position()).is_empty(),
        "eaten, not dropped"
    );
}

#[test]
fn feeding_a_cub_bamboo_helps_it_grow() {
    let fixture = field("panda_feed_cub");
    let world = &fixture.world;
    let cub = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    cub.set_age(BABY_AGE);
    let player = spawn_player(world, on_floor(0, 2));
    hold(&player, ItemStack::with_count(&vanilla_items::BAMBOO, 2));

    assert!(interact(&player, &cub).consumes_action());
    assert!(cub.get_age() > BABY_AGE);
    assert!(!cub.is_in_love());
    assert_eq!(held(&player).count, 1);
}

#[test]
fn a_panda_picks_bamboo_off_the_ground() {
    let fixture = field("panda_pick_up");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let item = world
        .spawn_item(on_floor(2, 0), ItemStack::new(&vanilla_items::BAMBOO))
        .unwrap_or_else(|| panic!("the bamboo dropped"));
    item.set_no_pickup_delay();

    assert!(
        tick_until(world, &[&panda], MOOD_TICKS, || panda
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::BAMBOO)),
        "the panda took the bamboo"
    );
    assert!(item.is_removed());
}

#[test]
fn a_lazy_panda_lies_on_its_back_until_touched() {
    let fixture = field("panda_lazy");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Lazy);
    let player = spawn_player(world, on_floor(0, 12));

    assert!(tick_until(world, &[&panda], MOOD_TICKS, || panda.is_on_back()));
    assert!(!panda.can_perform_action());
    assert_eq!(interact(&player, &panda), InteractionResult::Success);
    assert!(!panda.is_on_back());
}

#[test]
fn only_lazy_pandas_lie_about() {
    let fixture = field("panda_not_lazy");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);

    assert!(!tick_until(world, &[&panda], MOOD_TICKS, || panda.is_on_back()));
}

#[test]
fn a_playful_panda_rolls_about() {
    let fixture = field("panda_playful");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Playful);

    assert!(tick_until(world, &[&panda], MOOD_TICKS, || panda.is_rolling()));
}

#[test]
fn a_worried_panda_hides_from_thunder_and_will_not_be_fed() {
    let fixture = field("panda_worried");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Worried);
    let player = spawn_player(world, on_floor(0, 2));
    {
        let mut weather = world.weather.lock();
        weather.rain_level = 1.0;
        weather.thunder_level = 1.0;
    }

    tick(world, &[&panda]);
    assert!(panda.is_scared());
    assert!(panda.is_sitting());
    hold(&player, ItemStack::new(&vanilla_items::BAMBOO));
    assert_eq!(interact(&player, &panda), InteractionResult::Pass);

    {
        let mut weather = world.weather.lock();
        weather.rain_level = 0.0;
        weather.thunder_level = 0.0;
    }
    tick(world, &[&panda]);
    assert!(!panda.is_scared());
    assert!(
        !panda.is_sitting(),
        "it stands back up once the storm passes"
    );
}

#[test]
fn pandas_cannot_be_leashed() {
    let fixture = field("panda_leash");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);

    assert!(!panda.as_leashable().is_some_and(Leashable::can_be_leashed));
}
#[test]
fn a_busy_panda_does_not_jump_at_a_sneeze() {
    let fixture = field("panda_sneeze_busy");
    let world = &fixture.world;
    let cub = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    cub.set_age(BABY_AGE);
    let sitter = spawn_panda(world, on_floor(3, 0), Gene::Normal);
    for _ in 0..5 {
        tick(world, &[&sitter]);
    }
    assert!(sitter.on_ground());
    sitter.sit(true);

    cub.after_sneeze();
    assert!(
        sitter.velocity().y <= MIN_JUMP_SPEED,
        "a sitting panda stays put"
    );
}

#[test]
fn a_sitting_panda_takes_no_more_bamboo() {
    let fixture = field("panda_feed_sitting");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let player = spawn_player(world, on_floor(0, 2));
    panda.set_in_love_time(IN_LOVE_TIME);
    hold(&player, ItemStack::with_count(&vanilla_items::BAMBOO, 2));

    assert!(interact(&player, &panda).consumes_action());
    assert!(panda.is_sitting());
    assert_eq!(interact(&player, &panda), InteractionResult::Pass);
    assert_eq!(held(&player).count, 1);
}

#[test]
fn a_panda_leaves_food_it_cannot_eat_on_the_ground() {
    let fixture = field("panda_pick_up_stone");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let item = world
        .spawn_item(on_floor(0, 0), ItemStack::new(&vanilla_items::STONE))
        .unwrap_or_else(|| panic!("the stone dropped"));
    item.set_no_pickup_delay();

    for _ in 0..PICK_UP_CHECK_TICKS {
        tick(world, &[&panda]);
    }
    assert!(panda.equipment_in_slot(EquipmentSlot::MainHand).is_empty());
    assert!(!item.is_removed());
}

/// Vanilla `PandaRollGoal`: a playful panda rolls one goal tick in 30, eight times as
/// often as a cub.
#[test]
fn a_playful_panda_rolls_over_and_over() {
    let fixture = field("panda_playful_often");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Playful);

    let mut rolls = 0;
    let mut was_rolling = false;
    for _ in 0..ROLL_COUNT_TICKS {
        tick(world, &[&panda]);
        let rolling = panda.is_rolling();
        rolls += usize::from(rolling && !was_rolling);
        was_rolling = rolling;
    }
    assert!(rolls >= MIN_PLAYFUL_ROLLS, "{rolls} rolls");
}
