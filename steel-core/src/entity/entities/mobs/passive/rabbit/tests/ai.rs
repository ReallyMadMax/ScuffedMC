//! The rabbit's hopping movement and goals.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{
    RabbitVariant, vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items,
};
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::super::goals::{RabbitAvoidEntityGoal, RaidGardenGoal};
use super::{FLOOR_Y, meadow, on_floor, rabbit, set, shared, spawn_player, tick_until};
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{RabbitEntity, SilverfishEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, Mob, PathfinderMob, SharedEntity, next_entity_id,
};
use crate::player::Player;
use crate::test_support::dropped_items;
use crate::world::World;

/// Vanilla `Rabbit.JUMP_DELAY_TICKS` and `PANIC_JUMP_DELAY_TICKS`: a landed rabbit rests
/// this many ticks before hopping again, at walking and at fleeing speed.
const JUMP_DELAY_TICKS: usize = 10;
const PANIC_JUMP_DELAY_TICKS: usize = 3;
/// Vanilla `Rabbit.JUMP_DURATION_IN_TICKS`.
const JUMP_DURATION_TICKS: usize = 15;
/// A rabbit dropped from this high above the meadow is still falling once a hop is over.
const FALL_HEIGHT: f64 = 20.0;
/// Vanilla `getBreedOffspring`: one kit in twenty takes its biome's wild coat, so this many
/// all but surely include one.
const WILD_COAT_TRIES: usize = 1000;
/// Vanilla `customServerAiStep`: the killer bunny pounces on targets nearer than four
/// blocks.
const POUNCE_DISTANCE: i32 = 4;
const POUNCE_TICKS: usize = 40;
/// A home this small, twelve blocks off, leaves the carrot field outside it.
const FAR_HOME_RADIUS: i32 = 2;
/// Vanilla `RabbitMoveControl.setWantedPosition`'s speed in water, and the rabbit's
/// `STROLL_SPEED_MOD`.
const IN_WATER_SPEED: f64 = 1.5;
const STROLL_SPEED: f64 = 0.6;
/// Vanilla `Rabbit.FLEE_SPEED_MOD`.
const FLEE_SPEED: f64 = 2.2;
/// Vanilla `RabbitAvoidEntityGoal` flees players within this many blocks.
const AVOID_PLAYER_DISTANCE: f64 = 8.0;
/// ...and monsters within this many.
const AVOID_MONSTER_DISTANCE: f64 = 4.0;
/// Vanilla `RaidGardenGoal`: a rabbit that ate waits this long before raiding again.
const MORE_CARROTS_DELAY: i32 = 40;
/// Vanilla `Animal.finalizeSpawnChildFromBreeding`'s parent cooldown.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;

const HOP_TICKS: usize = 600;
const FLEE_TICKS: usize = 600;
const FLEE_TRIES: usize = 50;
const ATTACK_TICKS: usize = 600;
const BREEDING_TICKS: usize = 1200;
const TEMPT_TICKS: usize = 600;
const RAID_TICKS: usize = 20;

/// The ripe carrot field: farmland on the meadow at the origin with ripe carrots on it.
const CARROT_POS: BlockPos = BlockPos::new(0, FLOOR_Y + 1, 0);

fn plant_carrot(world: &Arc<World>, age: u8) {
    if world.get_block_state(CARROT_POS.below()).get_block() != &vanilla_blocks::FARMLAND {
        set(world, CARROT_POS.below(), &vanilla_blocks::FARMLAND);
    }
    let carrot = vanilla_blocks::CARROTS
        .default_state()
        .set_value(&BlockStateProperties::AGE_7, age);
    assert!(world.set_block(CARROT_POS, carrot, UpdateFlags::UPDATE_ALL));
}

fn carrot_age(world: &World) -> Option<u8> {
    let state = world.get_block_state(CARROT_POS);
    (state.get_block() == &vanilla_blocks::CARROTS)
        .then(|| state.get_value(&BlockStateProperties::AGE_7))
}

/// A rabbit standing in the carrots, on the farmland.
fn rabbit_in_carrots(world: &Arc<World>) -> Arc<RabbitEntity> {
    let farmland_top = f64::from(FLOOR_Y) + 15.0 / 16.0;
    rabbit(world, DVec3::new(0.5, farmland_top, 0.5))
}

/// A rabbit without goals, landed on the floor at `x`, `z`, so it can path.
fn idle_rabbit(world: &Arc<World>, x: i32, z: i32) -> Arc<RabbitEntity> {
    let rabbit = rabbit(world, on_floor(x, z));
    rabbit.remove_free_will();
    assert!(tick_until(world, &[shared(&rabbit)], 20, || rabbit.on_ground()));
    rabbit
}

/// How many ticks the rabbit spends on the ground between each hop and the next, over
/// `ticks` ticks of following its path.
fn rests_between_hops(
    world: &World,
    entities: &[SharedEntity],
    rabbit: &RabbitEntity,
    ticks: usize,
) -> Vec<usize> {
    let mut rests = Vec::new();
    let mut resting = 0;
    let mut hopped = false;
    for _ in 0..ticks {
        super::tick(world, entities);
        if rabbit.on_ground() {
            resting += 1;
        } else {
            if hopped && resting > 0 {
                rests.push(resting);
            }
            hopped = true;
            resting = 0;
        }
    }
    rests
}

#[test]
fn a_rabbit_hops_along_its_path() {
    let fixture = meadow("rabbit_hops", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = idle_rabbit(world, -5, 2);
    let target = on_floor(5, 2);
    assert!(rabbit.move_to_pos(target, 1.0));
    let mut airborne = false;

    let arrived = tick_until(world, &[shared(&rabbit)], HOP_TICKS, || {
        airborne |= !rabbit.on_ground();
        rabbit.position().distance(target) < 1.5
    });

    assert!(arrived, "the rabbit ended at {}", rabbit.position());
    assert!(airborne, "rabbits only move by hopping");
}

#[test]
fn a_walking_rabbit_rests_between_hops() {
    let fixture = meadow("rabbit_hop_rests", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = idle_rabbit(world, -6, 2);
    assert!(rabbit.move_to_pos(on_floor(6, 2), 1.0));

    let rests = rests_between_hops(world, &[shared(&rabbit)], &rabbit, 200);

    assert!(rests.len() >= 3, "{rests:?}");
    assert!(
        rests.iter().all(|rest| *rest > JUMP_DELAY_TICKS),
        "{rests:?}"
    );
}

#[test]
fn a_fleeing_rabbit_barely_rests_between_hops() {
    let fixture = meadow("rabbit_flee_rests", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = idle_rabbit(world, -6, 2);
    assert!(rabbit.move_to_pos(on_floor(6, 2), FLEE_SPEED));

    let rests = rests_between_hops(world, &[shared(&rabbit)], &rabbit, 100);

    assert!(rests.len() >= 3, "{rests:?}");
    // The landing tick, then the delay.
    assert!(
        rests.iter().all(|rest| *rest == PANIC_JUMP_DELAY_TICKS + 1),
        "{rests:?}"
    );
}

#[test]
fn a_hurt_rabbit_panics_and_flees_at_full_speed() {
    let fixture = meadow("rabbit_panic", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = rabbit(world, on_floor(0, 0));
    assert!(rabbit.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::MOB_ATTACK),
        1.0
    ));
    let entities = [shared(&rabbit)];

    assert!(
        tick_until(world, &entities, FLEE_TICKS, || rabbit.is_panicking()
            && rabbit.next_jump_speed().to_bits() == FLEE_SPEED.to_bits()),
        "the rabbit panics at {} speed",
        rabbit.next_jump_speed()
    );
    let rests = rests_between_hops(world, &entities, &rabbit, 60);
    assert!(
        rests.iter().any(|rest| *rest < JUMP_DELAY_TICKS),
        "a panicking rabbit hops at fleeing speed: {rests:?}"
    );
}

#[test]
fn rabbits_flee_nearby_players() {
    let fixture = meadow("rabbit_avoids_players", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 8));
    let rabbit = rabbit(world, on_floor(3, 8));

    assert!(
        tick_until(world, &[shared(&rabbit)], FLEE_TICKS, || {
            rabbit.position().distance(player.position()) > AVOID_PLAYER_DISTANCE
        }),
        "the rabbit fled, ending at {}",
        rabbit.position()
    );
}

#[test]
fn only_non_creative_players_scare_a_rabbit_and_never_the_killer_bunny() {
    let fixture = meadow("rabbit_avoid_goal", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 8));
    let rabbit = idle_rabbit(world, 3, 8);
    let mut goal = RabbitAvoidEntityGoal::players();
    // The flight spot is random; one of many tries finds one in the open meadow.
    let scared =
        |goal: &mut RabbitAvoidEntityGoal| (0..FLEE_TRIES).any(|_| goal.can_use(rabbit.as_ref()));

    assert!(scared(&mut goal), "a survival player");
    player.restore_game_modes(GameType::Creative, None);
    assert!(!scared(&mut goal), "a creative player");
    player.restore_game_modes(GameType::Survival, None);
    rabbit.set_variant(RabbitVariant::Evil);
    assert!(!scared(&mut goal), "the killer bunny");
}

#[test]
fn rabbits_flee_monsters() {
    let fixture = meadow("rabbit_avoids_monsters", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let silverfish = Arc::new(SilverfishEntity::new(
        &vanilla_entities::SILVERFISH,
        next_entity_id(),
        on_floor(0, -4),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SilverfishEntity>::clone(&silverfish))
        .expect("the silverfish attaches to the loaded chunk");
    let rabbit = rabbit(world, on_floor(2, -4));

    assert!(
        tick_until(world, &[shared(&rabbit)], FLEE_TICKS, || {
            rabbit.position().distance(silverfish.position()) > AVOID_MONSTER_DISTANCE
        }),
        "the rabbit fled the silverfish, ending at {}",
        rabbit.position()
    );
}

#[test]
fn the_killer_bunny_hunts_players_instead_of_fleeing() {
    let fixture = meadow("rabbit_killer_bunny", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 8));
    let rabbit = rabbit(world, on_floor(4, 8));
    rabbit.set_variant(RabbitVariant::Evil);
    let health = player.get_health();

    assert!(
        tick_until(world, &[shared(&rabbit)], ATTACK_TICKS, || {
            player.get_health() < health
        }),
        "the killer bunny bit the player, ending at {}",
        rabbit.position()
    );
}

#[test]
fn rabbits_follow_players_holding_carrots() {
    let fixture = meadow("rabbit_tempted", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(-6, 0));
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::CARROT),
    );
    let rabbit = rabbit(world, on_floor(2, 0));

    assert!(
        tick_until(world, &[shared(&rabbit)], TEMPT_TICKS, || {
            rabbit.position().distance(player.position()) < 3.5
        }),
        "the rabbit came to the carrot, ending at {}",
        rabbit.position()
    );
}

#[test]
fn rabbits_bred_with_carrots_have_a_baby_with_a_parents_coat() {
    let fixture = meadow("rabbit_breeding", &vanilla_biomes::DESERT);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(-10, -10));
    let first = rabbit(world, on_floor(0, 4));
    let second = rabbit(world, on_floor(2, 4));
    first.set_variant(RabbitVariant::Black);
    second.set_variant(RabbitVariant::White);
    for parent in [&first, &second] {
        player.inventory.lock().set_item_in_hand(
            InteractionHand::MainHand,
            ItemStack::new(&vanilla_items::CARROT),
        );
        let _ = parent.mob_interact(&player, InteractionHand::MainHand);
        assert!(parent.is_in_love());
    }
    let near = || {
        world.get_entities_in_aabb_matching(
            &WorldAabb::of_size(on_floor(1, 4), 16.0, 8.0, 16.0),
            |entity| entity.entity_type() == &vanilla_entities::RABBIT,
        )
    };

    assert!(
        tick_until(
            world,
            &[shared(&first), shared(&second)],
            BREEDING_TICKS,
            || { near().len() > 2 }
        ),
        "the pair breeds"
    );

    let babies: Vec<_> = near()
        .into_iter()
        .filter(|entity| entity.uuid() != first.uuid() && entity.uuid() != second.uuid())
        .collect();
    assert_eq!(babies.len(), 1);
    let Some(baby) = babies[0].downcast_ref::<RabbitEntity>() else {
        panic!("a rabbit's baby is a rabbit");
    };
    assert!(AgeableMob::is_baby(baby));
    assert!(
        [
            RabbitVariant::Black,
            RabbitVariant::White,
            RabbitVariant::Gold
        ]
        .contains(&baby.variant()),
        "{:?}",
        baby.variant()
    );
    for parent in [&first, &second] {
        let age = parent.get_age();
        assert!(
            (PARENT_AGE_AFTER_BREEDING - 2..=PARENT_AGE_AFTER_BREEDING).contains(&age),
            "{age}"
        );
    }
}

#[test]
fn a_rabbit_standing_in_ripe_carrots_nibbles_them() {
    let fixture = meadow("rabbit_raids_garden", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);

    assert!(
        tick_until(world, &[shared(&rabbit)], RAID_TICKS, || carrot_age(world)
            == Some(6)),
        "the rabbit ate, the carrots are {:?}",
        carrot_age(world)
    );
    assert!(rabbit.more_carrot_ticks() > 0);
}

#[test]
fn raiding_needs_mob_griefing() {
    let fixture = meadow("rabbit_raid_griefing", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    world.set_game_rule(&MOB_GRIEFING, false);
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);
    let mut goal = RaidGardenGoal::new();

    assert!(!goal.can_use(rabbit.as_ref()));
    world.set_game_rule(&MOB_GRIEFING, true);
    assert!(
        goal.can_use(rabbit.as_ref()),
        "without griefing the search waits for the rule rather than a cooldown"
    );
}

#[test]
fn a_raid_nibbles_one_age_off_ripe_carrots_and_waits() {
    let fixture = meadow("rabbit_raid_goal", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);
    let entity = shared(&rabbit);
    let mut goal = RaidGardenGoal::new();

    assert!(goal.can_use(rabbit.as_ref()));
    goal.start(rabbit.as_ref());
    goal.tick(rabbit.as_ref(), &entity);

    assert_eq!(carrot_age(world), Some(6));
    assert_eq!(rabbit.more_carrot_ticks(), MORE_CARROTS_DELAY);
    assert!(
        !goal.can_continue_to_use(rabbit.as_ref()),
        "vanilla's raid never continues"
    );
    rabbit.set_more_carrot_ticks(0);
    plant_carrot(world, 7);
    assert!(
        !goal.can_use(rabbit.as_ref()),
        "the goal waits ten checks after a raid"
    );
}

#[test]
fn a_full_rabbit_and_unripe_carrots_are_left_alone() {
    let fixture = meadow("rabbit_raid_full", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);
    rabbit.set_more_carrot_ticks(MORE_CARROTS_DELAY);
    let mut goal = RaidGardenGoal::new();
    assert!(!goal.can_use(rabbit.as_ref()), "a rabbit that just ate");

    rabbit.set_more_carrot_ticks(0);
    plant_carrot(world, 6);
    let mut goal = RaidGardenGoal::new();
    assert!(!goal.can_use(rabbit.as_ref()), "carrots that are not ripe");
}

#[test]
fn carrots_eaten_down_to_nothing_disappear_without_drops() {
    let fixture = meadow("rabbit_raid_last_bite", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);
    let entity = shared(&rabbit);
    let mut goal = RaidGardenGoal::new();
    assert!(goal.can_use(rabbit.as_ref()));
    // Another player harvested and replanted the carrots since the rabbit chose them.
    plant_carrot(world, 0);

    goal.start(rabbit.as_ref());
    goal.tick(rabbit.as_ref(), &entity);

    assert!(world.get_block_state(CARROT_POS).is_air());
    assert!(
        dropped_items(world, CARROT_POS.get_center()).is_empty(),
        "vanilla clears the block before destroying it, so nothing drops"
    );
}

#[test]
fn a_rabbits_appetite_returns_over_time() {
    let fixture = meadow("rabbit_appetite", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = rabbit(world, on_floor(0, 0));
    rabbit.remove_free_will();
    rabbit.set_more_carrot_ticks(MORE_CARROTS_DELAY);

    assert!(
        tick_until(world, &[shared(&rabbit)], 400, || rabbit
            .more_carrot_ticks()
            == 0),
        "the cooldown ran out"
    );
}

#[test]
fn a_swimming_rabbit_always_paddles_at_one_and_a_half() {
    let fixture = meadow("rabbit_paddles", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let pond = BlockPos::new(4, FLOOR_Y, 4);
    set(world, pond.below(), &vanilla_blocks::STONE);
    set(world, pond, &vanilla_blocks::WATER);
    let rabbit = rabbit(world, pond.get_bottom_center());
    rabbit.remove_free_will();
    assert!(tick_until(world, &[shared(&rabbit)], 20, || rabbit.is_in_water()));
    let speed = || {
        rabbit
            .mob_base()
            .controls()
            .lock()
            .move_control
            .speed_modifier()
    };

    rabbit.set_wanted_position(on_floor(8, 4), STROLL_SPEED);
    assert_eq!(speed(), IN_WATER_SPEED);
    rabbit.set_speed_modifier(0.0);
    assert_eq!(speed(), IN_WATER_SPEED);
}

#[test]
fn a_hop_ends_after_fifteen_ticks_even_in_mid_air() {
    let fixture = meadow("rabbit_hop_duration", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = rabbit(world, on_floor(0, 0) + DVec3::new(0.0, FALL_HEIGHT, 0.0));
    rabbit.remove_free_will();
    rabbit.start_jumping();
    let mut hop_ticks = 0;

    assert!(
        tick_until(world, &[shared(&rabbit)], JUMP_DURATION_TICKS * 2, || {
            hop_ticks += 1;
            !rabbit.is_jumping()
        }),
        "the hop ended"
    );
    assert!(!rabbit.on_ground(), "the rabbit is still falling");
    // The hop's fifteen ticks, then the tick that ends it.
    assert_eq!(hop_ticks, JUMP_DURATION_TICKS + 1);
}

#[test]
fn a_kit_bred_in_the_desert_sometimes_takes_its_gold_coat() {
    let fixture = meadow("rabbit_wild_coat", &vanilla_biomes::DESERT);
    let world = &fixture.world;
    let first = rabbit(world, on_floor(0, 4));
    let second = rabbit(world, on_floor(2, 4));
    first.set_variant(RabbitVariant::White);
    second.set_variant(RabbitVariant::White);

    let gold = (0..WILD_COAT_TRIES).any(|_| {
        first
            .get_breed_offspring(world, second.as_ref())
            .and_then(|kit| {
                kit.downcast_ref::<RabbitEntity>()
                    .map(RabbitEntity::variant)
            })
            == Some(RabbitVariant::Gold)
    });

    assert!(gold, "two white parents in the desert had a gold kit");
}

/// A killer bunny without goals, landed on the floor at `x`, `z`.
fn idle_killer_bunny(world: &Arc<World>, x: i32, z: i32) -> Arc<RabbitEntity> {
    let rabbit = rabbit(world, on_floor(x, z));
    rabbit.set_variant(RabbitVariant::Evil);
    rabbit.remove_free_will();
    assert!(tick_until(world, &[shared(&rabbit)], 20, || rabbit.on_ground()));
    rabbit
}

#[test]
fn the_killer_bunny_pounces_on_a_target_within_four_blocks() {
    let fixture = meadow("rabbit_killer_pounce", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 8));
    let target: SharedEntity = Arc::<Player>::clone(&player);
    let near = idle_killer_bunny(world, POUNCE_DISTANCE - 1, 8);
    let far = idle_killer_bunny(world, -POUNCE_DISTANCE - 1, 8);
    assert!(near.set_target(Some(&target)));
    assert!(far.set_target(Some(&target)));
    let entities = [shared(&near), shared(&far)];
    let mut far_hopped = false;

    assert!(
        tick_until(world, &entities, POUNCE_TICKS, || {
            far_hopped |= !far.on_ground();
            !near.on_ground()
        }),
        "the near bunny pounced"
    );
    for _ in 0..POUNCE_TICKS {
        super::tick(world, &entities);
        far_hopped |= !far.on_ground();
    }
    assert!(!far_hopped, "the far bunny stays put without goals");
}

#[test]
fn a_rabbit_homed_away_from_the_carrots_leaves_them_alone() {
    let fixture = meadow("rabbit_raid_home", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    plant_carrot(world, 7);
    let rabbit = rabbit_in_carrots(world);
    rabbit.set_home_to(BlockPos::new(12, FLOOR_Y + 1, 12), FAR_HOME_RADIUS);
    let mut goal = RaidGardenGoal::new();

    assert!(!goal.can_use(rabbit.as_ref()));
}
