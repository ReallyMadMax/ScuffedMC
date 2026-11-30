//! The axolotl's brain: playing dead, hunting, helping players, temptation and breeding.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_variant::AxolotlVariant;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::random::Random as _;
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::{IN_WATER, ON_LAND, axolotl, hold, pool, set, spawn_player, tick, tick_until};
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{AxolotlEntity, CodEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, Mob as _, MobEffectInstance, PathfinderMob as _,
    SharedEntity, next_entity_id,
};
use crate::player::Player;
use crate::test_support::legacy_random_where;
use crate::world::World;

/// Vanilla `Axolotl.TOTAL_PLAYDEAD_TIME`, in ticks.
const PLAY_DEAD_TICKS: i32 = 200;
/// Vanilla `AxolotlAi.updateActivity`: the cooldown after a hunt, in ticks.
const HUNTING_COOLDOWN: i64 = 2400;
/// Vanilla `Axolotl.applySupportingEffects`: regeneration a fresh kill grants...
const REGEN_BUFF_BASE_DURATION: i32 = 100;
/// ...and the longest it stacks to.
const REGEN_BUFF_MAX_DURATION: i32 = 2400;
/// Enough hits for a play-dead roll to land almost surely.
const HURT_ATTEMPTS: usize = 200;
/// Longer than a sensor scan, within which play dead starts.
const SENSOR_TICKS: usize = 40;
const HUNTING_TICKS: usize = 1200;
/// The hunting tank's water, inside the pool.
const TANK_MIN: BlockPos = BlockPos::new(4, 41, 6);
const TANK_MAX: BlockPos = BlockPos::new(7, 41, 9);
/// The tank's walls and lid reach two blocks above the pool's water.
const TANK_WALL_TOP_Y: i32 = 46;
/// Vanilla `FollowTemptation.DEFAULT_CLOSE_ENOUGH_DIST`: a tempted mob comes this close.
const TEMPTED_CLOSE_ENOUGH_DIST: f64 = 2.5;
/// Over twice the slowest of 1000 measured approaches (79 ticks).
const TEMPT_TICKS: usize = 200;
const BREEDING_TICKS: usize = 600;

fn player_attack(player: &Arc<Player>) -> DamageSource {
    DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(player) as SharedEntity)
}

fn cod(world: &Arc<World>, position: DVec3) -> Arc<CodEntity> {
    let cod = Arc::new(CodEntity::new(
        &vanilla_entities::COD,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CodEntity>::clone(&cod))
        .expect("the cod attaches to the loaded chunk");
    cod.refresh_fluid_contact();
    cod
}

fn shared(axolotl: &Arc<AxolotlEntity>) -> SharedEntity {
    Arc::<AxolotlEntity>::clone(axolotl)
}

#[test]
fn the_play_dead_roll_needs_water_an_attacker_and_survivable_damage() {
    let fixture = pool("axolotl_play_dead_roll");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    let swimmer = axolotl(world, IN_WATER);
    let walker = axolotl(world, ON_LAND);
    let attack = player_attack(&player);
    let generic = DamageSource::environment(&vanilla_damage_types::GENERIC);
    let rolls_dead = || {
        legacy_random_where(|random| {
            random.next_i32_bounded(3) == 0 && random.next_i32_bounded(3) < 2
        })
    };
    let rolls_alive = || legacy_random_where(|random| random.next_i32_bounded(3) != 0);

    assert!(swimmer.should_play_dead(&attack, 2.0, &mut rolls_dead()));
    assert!(!swimmer.should_play_dead(&attack, 2.0, &mut rolls_alive()));
    assert!(
        !walker.should_play_dead(&attack, 2.0, &mut rolls_dead()),
        "only in water"
    );
    assert!(
        !swimmer.should_play_dead(&generic, 2.0, &mut rolls_dead()),
        "only from an attacker"
    );
    assert!(
        !swimmer.should_play_dead(&attack, swimmer.get_health(), &mut rolls_dead()),
        "not from a killing blow"
    );
    let rolls_low = || {
        legacy_random_where(|random| {
            random.next_i32_bounded(3) == 0 && random.next_i32_bounded(3) >= 1
        })
    };
    assert!(
        !swimmer.should_play_dead(&attack, 1.0, &mut rolls_low()),
        "a light hit on a healthy axolotl needs a low roll"
    );
    swimmer.set_health(swimmer.get_max_health() / 4.0);
    assert!(
        swimmer.should_play_dead(&attack, 1.0, &mut rolls_low()),
        "a badly hurt axolotl plays dead from any hit"
    );
    swimmer.set_playing_dead(true);
    assert!(
        !swimmer.should_play_dead(&attack, 2.0, &mut rolls_dead()),
        "not while already playing dead"
    );
}

#[test]
fn a_hurt_axolotl_plays_dead_regenerating_then_recovers() {
    let fixture = pool("axolotl_play_dead");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    let victim = axolotl(world, IN_WATER);
    let entity = shared(&victim);
    let brain = victim.living_base().brain();
    let attack = player_attack(&player);

    let mut hits = 0;
    while !brain.has_memory_value(&memory::PLAY_DEAD_TICKS) {
        assert!(hits < HURT_ATTEMPTS, "a play-dead roll lands");
        victim.set_health(victim.get_max_health());
        let _ = victim.hurt_server(world, &attack, 2.0);
        hits += 1;
    }
    assert_eq!(
        brain.get_memory(&memory::PLAY_DEAD_TICKS),
        Some(PLAY_DEAD_TICKS)
    );

    tick(world, &[&entity]);
    assert!(victim.is_playing_dead());
    assert!(
        tick_until(world, &[&entity], SENSOR_TICKS, || victim
            .has_mob_effect(vanilla_mob_effects::REGENERATION)),
        "playing dead regenerates"
    );
    assert!(brain.is_active(Activity::PLAY_DEAD));

    assert!(
        tick_until(world, &[&entity], PLAY_DEAD_TICKS as usize, || !victim
            .is_playing_dead()),
        "the act ends"
    );
    // The countdown reads zero for a tick before it is forgotten.
    assert_eq!(brain.get_memory(&memory::PLAY_DEAD_TICKS), Some(0));
    tick(world, &[&entity]);
    assert!(!brain.has_memory_value(&memory::PLAY_DEAD_TICKS));
    assert!(
        !brain.has_memory_value(&memory::HURT_BY_ENTITY),
        "the attacker is forgotten with the act"
    );
    assert!(!brain.is_active(Activity::PLAY_DEAD));
}

#[test]
fn an_axolotl_playing_dead_does_not_swim() {
    let fixture = pool("axolotl_play_dead_still");
    let world = &fixture.world;
    let swimmer = axolotl(world, IN_WATER);
    let entity = shared(&swimmer);
    tick(world, &[&entity]);
    let swim_once = || {
        let target = swimmer.position() + DVec3::new(-3.0, 0.0, 0.0);
        assert!(
            swimmer.move_to_pos(target, 1.0),
            "the axolotl can swim ahead"
        );
        swimmer
            .mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_position(target, 1.0);
        swimmer.set_mob_speed(0.0);
        swimmer.tick_move_control();
        swimmer.get_speed()
    };

    assert!(swim_once() > 0.0, "a lively axolotl swims");
    swimmer.set_playing_dead(true);
    assert!(
        swim_once().abs() < f32::EPSILON,
        "playing dead, it lies still"
    );
}

#[test]
fn breeding_axolotls_leave_prey_alone() {
    let fixture = pool("axolotl_breeding_no_hunt");
    let world = &fixture.world;
    tank(world);
    let hunter = axolotl(world, on_tank_floor(TANK_MIN));
    let prey = cod(world, on_tank_floor(TANK_MAX));
    let Some(partner) = LivingEntityHandle::new(Arc::clone(&prey) as SharedEntity) else {
        panic!("the cod is living");
    };
    let brain = hunter.living_base().brain();
    brain.set_memory(&memory::BREED_TARGET, partner);
    let entities = [shared(&hunter), Arc::clone(&prey) as SharedEntity];

    for _ in 0..SENSOR_TICKS * 2 {
        tick(world, &[&entities[0], &entities[1]]);
        assert!(!brain.has_memory_value(&memory::ATTACK_TARGET));
    }

    brain.erase_memory(&memory::BREED_TARGET);
    assert!(
        tick_until(
            world,
            &[&entities[0], &entities[1]],
            SENSOR_TICKS * 2,
            || brain.has_memory_value(&memory::ATTACK_TARGET)
        ),
        "once done breeding the axolotl hunts again"
    );
}

/// Walls a small, one block deep tank into the pool, `TANK_MIN` to `TANK_MAX` inside, so
/// prey cannot flee and hunter and prey swim at one height.
///
/// In deeper water a fish resting on the floor directly below the axolotl stalemates the
/// hunt, as in vanilla: `MoveToTargetSink` counts the shared block as reached, the axolotl
/// neither sinks nor swims on, and its attack box has no vertical reach.
fn tank(world: &Arc<World>) {
    for x in TANK_MIN.x() - 1..=TANK_MAX.x() + 1 {
        for z in TANK_MIN.z() - 1..=TANK_MAX.z() + 1 {
            let inside = (TANK_MIN.x()..=TANK_MAX.x()).contains(&x)
                && (TANK_MIN.z()..=TANK_MAX.z()).contains(&z);
            let bottom = if inside {
                TANK_MAX.y() + 1
            } else {
                TANK_MIN.y()
            };
            for y in bottom..=TANK_WALL_TOP_Y {
                set(world, BlockPos::new(x, y, z), &vanilla_blocks::CLAY);
            }
        }
    }
}

/// Resting on the tank floor in the middle of `pos`'s block. Swimmers in one block deep
/// water must start low: vanilla paths swimmers from half a block above their feet, so one
/// floating higher would start its paths inside the tank's lid.
fn on_tank_floor(pos: BlockPos) -> DVec3 {
    DVec3::new(
        f64::from(pos.x()) + 0.5,
        f64::from(pos.y()),
        f64::from(pos.z()) + 0.5,
    )
}

#[test]
fn an_axolotl_hunts_down_a_fish_then_rests_from_hunting() {
    let fixture = pool("axolotl_hunting");
    let world = &fixture.world;
    tank(world);
    let hunter = axolotl(world, on_tank_floor(TANK_MIN));
    let prey = cod(world, on_tank_floor(TANK_MAX));
    let entities = [shared(&hunter), Arc::clone(&prey) as SharedEntity];

    assert!(
        tick_until(world, &[&entities[0], &entities[1]], HUNTING_TICKS, || prey
            .is_dead_or_dying()),
        "the cod is caught: hunter at {} targeting {:?} with cooldown {:?} and activities {:?}, cod at {} with {} health, attackable {:?}",
        hunter.position(),
        hunter
            .living_base()
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| target.id()),
        hunter
            .living_base()
            .brain()
            .has_memory_value(&memory::HAS_HUNTING_COOLDOWN),
        hunter.living_base().brain().active_activities(),
        prey.position(),
        prey.get_health(),
        hunter
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_ATTACKABLE)
            .map(|target| target.id()),
    );
    assert!(
        tick_until(world, &[&entities[0]], HUNTING_TICKS, || hunter
            .living_base()
            .brain()
            .has_memory_value(&memory::HAS_HUNTING_COOLDOWN)),
        "the hunt ends"
    );
    let cooldown = hunter
        .living_base()
        .brain()
        .time_until_expiry(&memory::HAS_HUNTING_COOLDOWN)
        .unwrap_or_default();
    assert!(
        (HUNTING_COOLDOWN - 2..=HUNTING_COOLDOWN).contains(&cooldown),
        "{cooldown}"
    );
}

#[test]
fn fish_out_of_the_water_are_left_alone() {
    let fixture = pool("axolotl_hunting_beached");
    let world = &fixture.world;
    let hunter = axolotl(world, IN_WATER);
    let prey = cod(world, ON_LAND);
    let entities = [shared(&hunter), Arc::clone(&prey) as SharedEntity];

    for _ in 0..SENSOR_TICKS * 2 {
        tick(world, &[&entities[0], &entities[1]]);
        assert!(
            !hunter
                .living_base()
                .brain()
                .has_memory_value(&memory::ATTACK_TARGET)
        );
    }
}

#[test]
fn a_player_who_finishes_off_an_axolotls_prey_is_healed_and_freed_of_mining_fatigue() {
    let fixture = pool("axolotl_supporting_effects");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    assert!(player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::MINING_FATIGUE,
        6000,
        2
    )));
    let hunter = axolotl(world, IN_WATER);
    let entity = shared(&hunter);
    let prey = cod(world, IN_WATER + DVec3::new(-1.0, 0.0, 0.0));
    let Some(target) = LivingEntityHandle::new(Arc::clone(&prey) as SharedEntity) else {
        panic!("the cod is living");
    };
    hunter
        .living_base()
        .brain()
        .set_memory(&memory::ATTACK_TARGET, target);
    tick(world, &[&entity]);
    assert!(hunter.living_base().brain().is_active(Activity::FIGHT));

    assert!(prey.hurt_server(world, &player_attack(&player), 100.0));
    assert!(prey.is_dead_or_dying());
    tick(world, &[&entity]);

    let Some(regeneration) = player.mob_effect(vanilla_mob_effects::REGENERATION) else {
        panic!("the player is healed");
    };
    assert_eq!(regeneration.duration(), REGEN_BUFF_BASE_DURATION);
    assert_eq!(regeneration.amplifier(), 0);
    assert!(!player.has_mob_effect(vanilla_mob_effects::MINING_FATIGUE));
}

#[test]
fn supporting_effects_stack_regeneration_up_to_two_minutes() {
    let fixture = pool("axolotl_supporting_effect_stacking");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    let helper = axolotl(world, IN_WATER);
    let regeneration = |player: &Player| {
        player
            .mob_effect(vanilla_mob_effects::REGENERATION)
            .map(|effect| effect.duration())
    };

    helper.apply_supporting_effects(&player);
    assert_eq!(regeneration(&player), Some(REGEN_BUFF_BASE_DURATION));
    helper.apply_supporting_effects(&player);
    assert_eq!(regeneration(&player), Some(2 * REGEN_BUFF_BASE_DURATION));

    assert!(player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::REGENERATION,
        REGEN_BUFF_MAX_DURATION - REGEN_BUFF_BASE_DURATION / 2,
        0
    )));
    helper.apply_supporting_effects(&player);
    assert_eq!(regeneration(&player), Some(REGEN_BUFF_MAX_DURATION));

    assert!(player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::REGENERATION,
        REGEN_BUFF_MAX_DURATION + 600,
        1
    )));
    helper.apply_supporting_effects(&player);
    assert_eq!(
        regeneration(&player),
        Some(REGEN_BUFF_MAX_DURATION + 600),
        "a longer regeneration is left alone"
    );
}

#[test]
fn a_kill_far_from_the_axolotl_earns_no_buff() {
    let fixture = pool("axolotl_supporting_effects_far");
    let world = &fixture.world;
    let player = spawn_player(world, DVec3::new(13.5, 80.0, 8.5));
    let hunter = axolotl(world, IN_WATER);
    let entity = shared(&hunter);
    let prey = cod(world, IN_WATER + DVec3::new(-1.0, 0.0, 0.0));
    let Some(target) = LivingEntityHandle::new(Arc::clone(&prey) as SharedEntity) else {
        panic!("the cod is living");
    };
    hunter
        .living_base()
        .brain()
        .set_memory(&memory::ATTACK_TARGET, target);
    tick(world, &[&entity]);

    assert!(prey.hurt_server(world, &player_attack(&player), 100.0));
    tick(world, &[&entity]);

    assert!(!player.has_mob_effect(vanilla_mob_effects::REGENERATION));
}

#[test]
fn axolotls_follow_players_holding_tropical_fish_out_of_the_water() {
    let fixture = pool("axolotl_tempting");
    let world = &fixture.world;
    // On land, where an untempted axolotl seldom wanders: tempting a player in the water was
    // judged by where the axolotl was at a set tick, but once close it keeps idling about
    // the player, so it was at times no closer than where it started.
    let player = spawn_player(world, ON_LAND);
    hold(
        &player,
        ItemStack::new(&vanilla_items::TROPICAL_FISH_BUCKET),
    );
    let follower = axolotl(world, IN_WATER + DVec3::new(3.0, 0.0, 0.0));
    let entity = shared(&follower);

    assert!(
        tick_until(world, &[&entity], TEMPT_TICKS, || {
            follower.position().distance(player.position()) < TEMPTED_CLOSE_ENOUGH_DIST
        }),
        "the axolotl comes to the player"
    );
    assert!(
        follower
            .living_base()
            .brain()
            .has_memory_value(&memory::TEMPTING_PLAYER)
    );
}

#[test]
fn bred_axolotls_have_a_persistent_baby_of_a_parents_variant() {
    let fixture = pool("axolotl_breeding");
    let world = &fixture.world;
    let first = axolotl(world, IN_WATER);
    let second = axolotl(world, IN_WATER + DVec3::new(1.0, 0.0, 0.0));
    first.set_variant(AxolotlVariant::Gold);
    second.set_variant(AxolotlVariant::Cyan);
    for parent in [&first, &second] {
        parent.set_in_love(None);
    }
    let entities = [shared(&first), shared(&second)];
    let babies = || {
        world.get_entities_of_class_matching(
            &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
            |entity| {
                entity.as_ageable_mob().is_some_and(AgeableMob::is_baby)
                    && entity.entity_type() == &vanilla_entities::AXOLOTL
            },
        )
    };

    assert!(
        tick_until(world, &[&entities[0], &entities[1]], BREEDING_TICKS, || {
            !babies().is_empty()
        }),
        "the pair breeds"
    );

    let babies = babies();
    let [baby] = babies.as_slice() else {
        panic!("one baby, found {}", babies.len());
    };
    let Some(baby) = baby.downcast_ref::<AxolotlEntity>() else {
        panic!("the baby is an axolotl");
    };
    assert!(
        [
            AxolotlVariant::Gold,
            AxolotlVariant::Cyan,
            AxolotlVariant::Blue
        ]
        .contains(&baby.variant()),
        "{:?}",
        baby.variant()
    );
    assert!(baby.is_persistence_required());
}
