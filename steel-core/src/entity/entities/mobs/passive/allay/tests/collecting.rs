//! Picking up items like the held one and bringing them to the liked player.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::PotionContents;
use steel_registry::item_stack::ItemStack;
use steel_registry::potion::PotionRef;
use steel_registry::{vanilla_game_rules, vanilla_items, vanilla_potions};
use steel_utils::Downcast as _;

use super::{
    ALLAY_START, FLOOR_Y, MAX_AI_TICKS, allay, drop_item, floor, hold, interact, items_near,
    shared, spawn_player, stack, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, Mob, SharedEntity};

fn potion(potion: PotionRef) -> ItemStack {
    PotionContents::create_item_stack(&vanilla_items::POTION, potion)
}

#[test]
fn it_wants_only_items_like_the_held_one_while_mobs_may_grief() {
    let fixture = floor("allay_wants_to_pick_up");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    assert!(
        !allay.wants_to_pick_up(&ItemStack::new(&vanilla_items::DIAMOND)),
        "an empty-handed allay wants nothing"
    );
    let player = spawn_player(world, "Picker", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert!(allay.wants_to_pick_up(&stack(&vanilla_items::DIAMOND, 7)));
    assert!(!allay.wants_to_pick_up(&ItemStack::new(&vanilla_items::EMERALD)));

    world.set_game_rule(&vanilla_game_rules::MOB_GRIEFING, false);
    assert!(!allay.wants_to_pick_up(&ItemStack::new(&vanilla_items::DIAMOND)));
}

#[test]
fn a_held_potion_only_matches_the_same_potion() {
    let fixture = floor("allay_wants_same_potion");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Brewer", ALLAY_START + DVec3::X);
    hold(&player, potion(&vanilla_potions::SWIFTNESS));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert!(allay.wants_to_pick_up(&potion(&vanilla_potions::SWIFTNESS)));
    assert!(!allay.wants_to_pick_up(&potion(&vanilla_potions::HEALING)));
}

#[test]
fn a_full_inventory_wants_no_more() {
    let fixture = floor("allay_full_inventory");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Hoarder", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let _ = allay
        .inventory
        .lock()
        .add_item(&stack(&vanilla_items::DIAMOND, 64));

    assert!(!allay.wants_to_pick_up(&ItemStack::new(&vanilla_items::DIAMOND)));
}

#[test]
fn picking_up_moves_the_whole_stack_into_the_inventory() {
    let fixture = floor("allay_pick_up_stack");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Stacker", ALLAY_START + DVec3::new(10.0, 0.0, 0.0));
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let item = drop_item(world, allay.position(), stack(&vanilla_items::DIAMOND, 12));

    allay.pick_up_item(world, &item);

    assert!(item.is_removed());
    let carried = allay.inventory_items();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].count(), 12);
}

/// Stress-tested: the allay flies to a matching item, picks it up and throws it to the
/// player who gave it the first one.
#[test]
fn it_fetches_matching_items_for_the_liked_player() {
    let fixture = floor("allay_fetches_for_player");
    let world = &fixture.world;
    let floor_top = f64::from(FLOOR_Y + 1);
    let allay = allay(world, ALLAY_START);
    let player_position = DVec3::new(-6.5, floor_top, 8.5);
    let player = spawn_player(world, "Fetcher", player_position);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let item = drop_item(
        world,
        DVec3::new(18.5, floor_top, 8.5),
        stack(&vanilla_items::DIAMOND, 2),
    );
    let entities: [SharedEntity; 2] = [shared(&allay), Arc::<ItemEntity>::clone(&item)];
    let entities: Vec<_> = entities.iter().collect();

    let picked_up = tick_until(world, &entities, MAX_AI_TICKS, || item.is_removed());
    assert!(picked_up, "the allay collected the diamonds");

    let thrower = allay.uuid();
    let delivered = tick_until(world, &[&shared(&allay)], MAX_AI_TICKS, || {
        allay.inventory_items().is_empty()
    });
    assert!(delivered, "the allay threw what it collected");
    let thrown: Vec<_> = items_near(world, player_position)
        .into_iter()
        .filter(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .is_some_and(|item| item.get_thrower() == Some(thrower))
        })
        .collect();
    assert_eq!(thrown.len(), 2, "one throw per diamond");
    for entity in thrown {
        assert!(
            entity.position().distance(player_position) < 8.0,
            "thrown near the player: {:?}",
            entity.position()
        );
    }
    assert!(
        allay
            .living_base()
            .brain()
            .has_memory_value(&memory::ITEM_PICKUP_COOLDOWN_TICKS)
            || allay.can_pick_up_loot(),
        "throws start the pickup cooldown"
    );
}

/// Stress-tested: with nothing to fetch, the allay flies back once its liked player is
/// more than 16 blocks away.
#[test]
fn it_stays_close_to_the_liked_player() {
    let fixture = floor("allay_stays_close");
    let world = &fixture.world;
    let floor_top = f64::from(FLOOR_Y + 1);
    let allay = allay(world, DVec3::new(-12.5, floor_top + 2.0, 8.5));
    let player_position = DVec3::new(26.5, floor_top, 8.5);
    let player = spawn_player(world, "Leader", allay.position() + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    assert!(player.try_set_position(player_position).is_ok());

    let followed = tick_until(world, &[&shared(&allay)], MAX_AI_TICKS, || {
        allay.position().distance(player_position) < 16.0
    });

    assert!(followed, "the allay came back: {:?}", allay.position());
}
