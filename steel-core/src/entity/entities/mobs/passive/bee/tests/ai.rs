//! The bee's goals: pollinating, heading home, growing crops, breeding and attacking.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_items, vanilla_mob_effects};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, Downcast as _};

use super::super::BeeEntity;
use super::super::goals::BeeGoToHiveGoal;
use super::{
    bees, center, field, held, hold, on_floor, place_hive, set, set_time_of_day, shared, spawn_bee,
    spawn_player, tick, tick_until, with_hive,
};
use crate::block_entity::entities::{BEEHIVE_MAX_OCCUPANTS, BeehiveBlockEntity};
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::{AgeableMob, Animal, Entity, EntityReference, LivingEntity, Mob, NeutralMob};
use crate::test_support::advance_test_game_time_to;
use crate::world::World;

/// Pollination takes over 400 ticks, then ends with a 20% chance each tick; flying to
/// the flower first takes a few dozen.
const POLLINATION_TICKS: usize = 4000;
const TRIP_TICKS: usize = 2000;
const LOCATE_TICKS: usize = 400;
const GROWTH_TICKS: usize = 3000;
const BREEDING_TICKS: usize = 2000;
const ATTACK_TICKS: usize = 600;
/// Vanilla `aiStep` checks the hive every 20 ticks.
const HIVE_CHECK_TICKS: usize = 21;
const MIDNIGHT: i64 = 18_000;
/// Vanilla `Bee.MAX_CROPS_GROWABLE`.
const MAX_CROPS: i32 = 10;
/// Vanilla `WitherRoseBlock.getBeeInteractionEffect`: two seconds of wither.
const WITHER_TICKS: i32 = 40;
const IN_LOVE_TIME: i32 = 600;
const STAY_OUT_FOREVER: i32 = 1_000_000;
const MAX_WHEAT_AGE: u8 = 7;

/// Advances the clock once and ticks every bee, as the world's entity tick does.
fn tick_all(world: &World, bees: &[&Arc<BeeEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for bee in bees {
        bee.advance_tick_count();
        Arc::<BeeEntity>::clone(bee).tick();
    }
}

/// Shuts a bee in a one-block glass cell over the crop below `pos`, standing on a carpet
/// so it stays above the crop instead of dropping into it.
fn crop_cell(world: &Arc<World>, pos: BlockPos) {
    for neighbor in [
        pos.north(),
        pos.south(),
        pos.east(),
        pos.west(),
        pos.above(),
    ] {
        set(world, neighbor, &vanilla_blocks::GLASS);
    }
    set(world, pos, &vanilla_blocks::WHITE_CARPET);
}

#[test]
fn a_bee_finds_a_nearby_flower_and_flies_off_with_its_nectar() {
    let fixture = field("bee_ai_pollinate");
    let world = &fixture.world;
    let flower = on_floor(3, 2);
    set(world, flower, &vanilla_blocks::DANDELION);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.state
        .lock()
        .remaining_cooldown_before_locating_new_flower = 0;

    let mut pollinated = false;
    let nectar = tick_until(world, &bee, POLLINATION_TICKS, || {
        pollinated |= bee.is_pollinating();
        bee.has_nectar()
    });
    assert!(pollinated, "the bee pollinated");
    assert!(nectar, "and came away with nectar");
    assert_eq!(bee.saved_flower_pos(), Some(flower));
    assert!(!bee.is_pollinating());
}

#[test]
fn rain_keeps_bees_off_flowers() {
    let fixture = field("bee_ai_rain");
    let world = &fixture.world;
    set(world, on_floor(2, 0), &vanilla_blocks::DANDELION);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.state
        .lock()
        .remaining_cooldown_before_locating_new_flower = 0;
    world.weather.lock().rain_level = 1.0;

    assert!(!tick_until(world, &bee, LOCATE_TICKS, || bee.is_pollinating()));
    assert_eq!(bee.saved_flower_pos(), None);
}

#[test]
fn a_bee_with_nectar_flies_home_and_goes_in() {
    let fixture = field("bee_ai_go_home");
    let world = &fixture.world;
    let hive = on_floor(8, 0).above();
    place_hive(world, hive, Direction::West);
    let bee = spawn_bee(world, center(on_floor(-4, 0).above()));
    bee.set_hive_pos(hive);
    bee.set_has_nectar(true);

    assert!(
        tick_until(world, &bee, TRIP_TICKS, || bee.is_removed()),
        "the bee flew home"
    );
    let occupants = with_hive(world, hive, BeehiveBlockEntity::occupants);
    assert_eq!(occupants.len(), 1);
    assert_eq!(
        occupants[0]
            .entity_data()
            .data()
            .as_compound()
            .byte("HasNectar"),
        Some(1)
    );
}

#[test]
fn bees_head_home_at_night_even_without_nectar() {
    let fixture = field("bee_ai_night");
    let world = &fixture.world;
    let hive = on_floor(5, 0).above();
    place_hive(world, hive, Direction::West);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_hive_pos(hive);
    set_time_of_day(world, MIDNIGHT);

    assert!(tick_until(world, &bee, TRIP_TICKS, || bee.is_removed()));
}

#[test]
fn a_homeless_bee_moves_into_the_nearest_hive_with_room() {
    let fixture = field("bee_ai_locate");
    let world = &fixture.world;
    let near = on_floor(4, 0).above();
    let far = on_floor(-9, 0).above();
    place_hive(world, near, Direction::West);
    place_hive(world, far, Direction::East);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_has_nectar(true);

    assert!(
        tick_until(world, &bee, LOCATE_TICKS, || bee.hive_pos().is_some()),
        "the bee found a hive"
    );
    assert_eq!(bee.hive_pos(), Some(near));
}

#[test]
fn a_full_hive_is_passed_over() {
    let fixture = field("bee_ai_locate_full");
    let world = &fixture.world;
    let full = on_floor(4, 0).above();
    let roomy = on_floor(-9, 0).above();
    place_hive(world, full, Direction::West);
    place_hive(world, roomy, Direction::East);
    with_hive(world, full, |hive| {
        for _ in 0..BEEHIVE_MAX_OCCUPANTS {
            hive.store_worldgen_bee(0);
        }
    });
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_has_nectar(true);
    // Keep the occupants inside while the bee looks.
    set_time_of_day(world, MIDNIGHT);

    assert!(tick_until(world, &bee, LOCATE_TICKS, || bee
        .hive_pos()
        .is_some()));
    assert_eq!(bee.hive_pos(), Some(roomy));
}

#[test]
fn a_bee_forgets_a_hive_that_is_gone() {
    let fixture = field("bee_ai_hive_gone");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_hive_pos(on_floor(4, 4));
    bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);

    assert!(tick_until(world, &bee, HIVE_CHECK_TICKS, || bee
        .hive_pos()
        .is_none()));
}

#[test]
fn a_bee_carrying_pollen_grows_the_crop_under_it() {
    let fixture = field("bee_ai_grow_crop");
    let world = &fixture.world;
    let hive = on_floor(6, 6).above();
    place_hive(world, hive, Direction::West);
    let crop = on_floor(0, 0);
    set(world, crop.below(), &vanilla_blocks::FARMLAND);
    set(world, crop, &vanilla_blocks::WHEAT);
    let above = crop.above();
    crop_cell(world, above);
    let bee = spawn_bee(world, center(above));
    bee.set_has_nectar(true);
    bee.set_hive_pos(hive);
    bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);
    let age = |world: &World| {
        world
            .get_block_state(crop)
            .get_value(&BlockStateProperties::AGE_7)
    };

    assert!(
        tick_until(world, &bee, GROWTH_TICKS, || age(world) > 0),
        "the wheat grew"
    );
    assert_eq!(bee.crops_grown_since_pollination(), 1);
}

#[test]
fn a_bee_stops_growing_crops_after_ten() {
    let fixture = field("bee_ai_crop_cap");
    let world = &fixture.world;
    let hive = on_floor(6, 6).above();
    place_hive(world, hive, Direction::West);
    let crop = on_floor(0, 0);
    set(world, crop.below(), &vanilla_blocks::FARMLAND);
    set(world, crop, &vanilla_blocks::WHEAT);
    crop_cell(world, crop.above());
    let bee = spawn_bee(world, center(crop.above()));
    bee.set_has_nectar(true);
    bee.set_hive_pos(hive);
    bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);
    bee.state.lock().num_crops_grown_since_pollination = MAX_CROPS;

    for _ in 0..GROWTH_TICKS {
        tick(world, &bee);
    }
    assert_eq!(
        world
            .get_block_state(crop)
            .get_value(&BlockStateProperties::AGE_7),
        0
    );
}

#[test]
fn a_bee_matures_sweet_berries_and_torchflowers_too() {
    let fixture = field("bee_ai_grow_other");
    let world = &fixture.world;
    let hive = on_floor(6, 6).above();
    place_hive(world, hive, Direction::West);
    let crop = on_floor(0, 0);
    set(world, crop.below(), &vanilla_blocks::FARMLAND);
    let budding = vanilla_blocks::TORCHFLOWER_CROP
        .default_state()
        .set_value(&BlockStateProperties::AGE_1, 1);
    assert!(world.set_block(crop, budding, UpdateFlags::UPDATE_ALL));
    crop_cell(world, crop.above());
    let bee = spawn_bee(world, center(crop.above()));
    bee.set_has_nectar(true);
    bee.set_hive_pos(hive);
    bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);

    assert!(
        tick_until(world, &bee, GROWTH_TICKS, || world
            .get_block_state(crop)
            .get_block()
            == &vanilla_blocks::TORCHFLOWER),
        "the torchflower bloomed"
    );

    let bush = on_floor(-6, -6);
    set(world, bush, &vanilla_blocks::SWEET_BERRY_BUSH);
    crop_cell(world, bush.above());
    let berry_bee = spawn_bee(world, center(bush.above()));
    berry_bee.set_has_nectar(true);
    berry_bee.set_hive_pos(hive);
    berry_bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);
    assert!(tick_until(world, &berry_bee, GROWTH_TICKS, || world
        .get_block_state(bush)
        .get_value(&BlockStateProperties::AGE_3)
        > 0));
}

#[test]
fn two_bees_in_love_have_a_baby() {
    let fixture = field("bee_ai_breed");
    let world = &fixture.world;
    let mother = spawn_bee(world, center(on_floor(0, 0).above()));
    let father = spawn_bee(world, center(on_floor(2, 0).above()));
    mother.set_in_love_time(IN_LOVE_TIME);
    father.set_in_love_time(IN_LOVE_TIME);

    let baby = (0..BREEDING_TICKS).find_map(|_| {
        tick_all(world, &[&mother, &father]);
        bees(world).into_iter().find(|entity| {
            entity
                .downcast_ref::<BeeEntity>()
                .is_some_and(AgeableMob::is_baby)
        })
    });
    assert!(baby.is_some(), "a baby bee was born");
}

#[test]
fn feeding_a_bee_a_flower_makes_it_fall_in_love() {
    let fixture = field("bee_ai_feed_flower");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    let player = spawn_player(world, center(on_floor(0, 2)));
    hold(&player, ItemStack::with_count(&vanilla_items::DANDELION, 2));

    let result = player.interact_on(bee.as_ref(), InteractionHand::MainHand, DVec3::ZERO);
    assert!(result.consumes_action());
    assert!(bee.is_in_love());
    assert_eq!(held(&player).count, 1);
}

#[test]
fn feeding_a_bee_a_wither_rose_withers_it_instead() {
    let fixture = field("bee_ai_feed_wither_rose");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    let player = spawn_player(world, center(on_floor(0, 2)));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::WITHER_ROSE, 2),
    );

    let result = player.interact_on(bee.as_ref(), InteractionHand::MainHand, DVec3::ZERO);
    assert!(result.consumes_action());
    assert!(!bee.is_in_love());
    assert_eq!(
        bee.mob_effect(vanilla_mob_effects::WITHER)
            .map(|effect| effect.duration()),
        Some(WITHER_TICKS)
    );
    assert_eq!(held(&player).count, 1);
}

#[test]
fn a_hurt_bee_and_its_hive_mates_sting_the_attacker() {
    let fixture = field("bee_ai_sting_back");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    let mate = spawn_bee(world, center(on_floor(1, 1).above()));
    // Standing on the floor: the player is not ticked, so it would not fall onto it.
    let player = spawn_player(world, on_floor(0, 3).get_bottom_center());
    tick_all(world, &[&bee, &mate]);
    tick_all(world, &[&bee, &mate]);

    let attack = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, shared(&player));
    assert!(bee.hurt_server(world, &attack, 1.0));
    let stung = (0..ATTACK_TICKS).any(|_| {
        tick_all(world, &[&bee, &mate]);
        // The player is not ticked here; let its hurt cooldown run out as its tick would.
        player.living_base().decrement_invulnerable_time();
        bee.has_stung()
    });
    assert!(stung, "the bee stung the player");
    assert!(player.has_mob_effect(vanilla_mob_effects::POISON));
    assert!(player.stinger_count() >= 1);
    assert!(
        mate.target()
            .is_some_and(|target| target.id() == player.id())
            || mate.has_stung(),
        "the hive mate joined in"
    );
    assert!(!bee.is_angry(), "stinging ends the anger");
}

#[test]
fn an_angry_bee_leaves_flowers_alone() {
    let fixture = field("bee_ai_angry_ignores");
    let world = &fixture.world;
    set(world, on_floor(2, 0), &vanilla_blocks::DANDELION);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.state
        .lock()
        .remaining_cooldown_before_locating_new_flower = 0;
    // Angry at someone who is not around, so it has nothing to chase either.
    bee.set_persistent_anger_target(Some(EntityReference::from_uuid(uuid::Uuid::new_v4())));
    bee.set_time_to_remain_angry(i64::try_from(LOCATE_TICKS).unwrap_or(i64::MAX) * 2);

    for _ in 0..LOCATE_TICKS {
        tick(world, &bee);
        assert!(bee.is_angry());
        assert!(!bee.is_pollinating(), "angry bees do not pollinate");
    }
}

#[test]
fn a_bee_forgets_a_flower_that_was_picked() {
    let fixture = field("bee_ai_flower_gone");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_saved_flower_pos(on_floor(3, 3));

    assert!(
        tick_until(world, &bee, LOCATE_TICKS, || bee
            .saved_flower_pos()
            .is_none()),
        "the flower check drops a flower that is not there"
    );
}

#[test]
fn a_bee_out_of_nectar_returns_to_its_known_flower() {
    let fixture = field("bee_ai_known_flower");
    let world = &fixture.world;
    let flower = on_floor(14, 0);
    set(world, flower, &vanilla_blocks::POPPY);
    let bee = spawn_bee(world, center(on_floor(-8, 0).above()));
    bee.set_saved_flower_pos(flower);
    bee.state.lock().ticks_without_nectar_since_exiting_hive =
        super::super::TICKS_BEFORE_GOING_TO_KNOWN_FLOWER + 1;

    assert!(
        tick_until(world, &bee, TRIP_TICKS, || bee
            .block_position()
            .closer_than(flower, 6.0)),
        "the bee came back to its flower"
    );
}

#[test]
fn a_bee_long_out_of_nectar_gives_up_and_goes_home() {
    let fixture = field("bee_ai_tired");
    let world = &fixture.world;
    let hive = on_floor(5, 0).above();
    place_hive(world, hive, Direction::West);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.set_hive_pos(hive);
    // One tick short of vanilla's 3600: the bee's own ticks without nectar tip it over.
    bee.state.lock().ticks_without_nectar_since_exiting_hive =
        super::super::TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME;

    assert!(tick_until(world, &bee, TRIP_TICKS, || bee.is_removed()));
}

#[test]
fn a_bee_keeps_out_of_a_hive_with_fire_beside_it() {
    let fixture = field("bee_ai_fire_hive");
    let world = &fixture.world;
    let hive = on_floor(5, 0).above();
    place_hive(world, hive, Direction::West);
    set(world, hive.east(), &vanilla_blocks::NETHERRACK);
    set(world, hive.east().above(), &vanilla_blocks::FIRE);
    let bee = spawn_bee(world, center(hive.west()));
    bee.set_hive_pos(hive);
    bee.set_has_nectar(true);

    assert!(!tick_until(world, &bee, LOCATE_TICKS, || bee.is_removed()));
    assert_eq!(
        with_hive(world, hive, BeehiveBlockEntity::occupant_count),
        0
    );
}

#[test]
fn getting_hurt_interrupts_pollinating() {
    let fixture = field("bee_ai_hurt_pollinating");
    let world = &fixture.world;
    set(world, on_floor(2, 1), &vanilla_blocks::DANDELION);
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    bee.state
        .lock()
        .remaining_cooldown_before_locating_new_flower = 0;
    assert!(tick_until(world, &bee, POLLINATION_TICKS, || bee.is_pollinating()));

    assert!(bee.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::CACTUS),
        1.0
    ));
    assert!(!bee.is_pollinating());
}

#[test]
fn a_bee_without_pollen_or_over_ripe_crops_grows_nothing() {
    let fixture = field("bee_ai_no_growth");
    let world = &fixture.world;
    let hive = on_floor(6, 6).above();
    place_hive(world, hive, Direction::West);
    let ripe = vanilla_blocks::WHEAT
        .default_state()
        .set_value(&BlockStateProperties::AGE_7, MAX_WHEAT_AGE);
    let crops = [on_floor(0, 0), on_floor(-4, -4)];
    for crop in crops {
        set(world, crop.below(), &vanilla_blocks::FARMLAND);
        crop_cell(world, crop.above());
    }
    set(world, crops[0], &vanilla_blocks::WHEAT);
    assert!(world.set_block(crops[1], ripe, UpdateFlags::UPDATE_ALL));
    let empty_handed = spawn_bee(world, center(crops[0].above()));
    let over_ripe = spawn_bee(world, center(crops[1].above()));
    over_ripe.set_has_nectar(true);
    for bee in [&empty_handed, &over_ripe] {
        bee.set_hive_pos(hive);
        bee.set_stay_out_of_hive_countdown(STAY_OUT_FOREVER);
    }

    for _ in 0..GROWTH_TICKS {
        tick_all(world, &[&empty_handed, &over_ripe]);
    }
    assert_eq!(
        world
            .get_block_state(crops[0])
            .get_value(&BlockStateProperties::AGE_7),
        0,
        "no pollen, no growth"
    );
    assert_eq!(world.get_block_state(crops[1]), ripe);
    assert_eq!(over_ripe.crops_grown_since_pollination(), 0);
}

#[test]
fn a_bee_at_its_hive_needs_no_trip_there() {
    let fixture = field("bee_ai_at_hive");
    let world = &fixture.world;
    let hive = on_floor(5, 0).above();
    place_hive(world, hive, Direction::West);
    let bee = spawn_bee(world, center(hive.west()));
    bee.set_hive_pos(hive);
    bee.set_has_nectar(true);
    let mut far = BeeGoToHiveGoal::new();
    assert!(
        !far.can_use(bee.as_ref()),
        "already within reach of the hive"
    );

    let away = spawn_bee(world, center(on_floor(-5, 0).above()));
    away.set_hive_pos(hive);
    away.set_has_nectar(true);
    assert!(far.can_use(away.as_ref()));
}
