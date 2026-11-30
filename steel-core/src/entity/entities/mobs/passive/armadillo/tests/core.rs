//! Saving, synced state, spawning, damage and the factory.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use steel_registry::entity_data::{ArmadilloState, EntityData};
use steel_registry::{sound_events, vanilla_blocks, vanilla_damage_types, vanilla_entities};
use steel_utils::{BlockPos, Downcast as _};

use super::{
    FLOOR_Y, darken, field, load, load_persistent, on_floor, set, spawn_armadillo, spawn_player,
    tick,
};
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ArmadilloEntity, MinecartEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, Animal, ENTITIES, Entity, EntitySpawnReason, LivingEntity, Mob, PathfinderMob,
    SharedEntity, SpawnPlacements, next_entity_id,
};
use crate::player::Player;
use crate::test_support::legacy_random;

const STATE_TAG: &str = "state";
const SCUTE_TIME_TAG: &str = "scute_time";
const SAVED_SCUTE_TIME: i32 = 1234;
/// Vanilla `pickNextScuteDropTime`: five to ten minutes, in ticks.
const MIN_SCUTE_TIME: i32 = 6000;
const MAX_SCUTE_TIME: i32 = 12_000;
/// Fresh armadillos sampled for their first scute timer, and how close to either end
/// of the range the samples must reach, in ticks.
const SCUTE_TIMER_SAMPLES: usize = 400;
const SCUTE_TIMER_SLACK: i32 = 300;
/// Vanilla `MobSensor` and `actuallyHurt`: danger is remembered this long, in ticks.
const DANGER_MEMORY_TICKS: i64 = 80;
const HIT: f32 = 5.0;
/// Vanilla `hurtServer`: a rolled-up armadillo takes `(damage - 1) / 2`.
const REDUCED_HIT: f32 = 2.0;
/// Vanilla `BABY_DIMENSIONS`: the adult box scaled by 0.6, eyes at 0.21875.
const BABY_WIDTH: f32 = 0.42;
const BABY_HEIGHT: f32 = 0.39;
const BABY_EYE_HEIGHT: f32 = 0.218_75;
/// Vanilla `Armadillo.BABY_SCALE`.
const BABY_SCALE: f32 = 0.6;
/// Vanilla `getMaxHeadYRot` of an unrolled armadillo, in degrees.
const MAX_HEAD_Y_ROT: f32 = 32.0;
/// A baby's age, in ticks.
const BABY_AGE: i32 = -24_000;

fn player_attack(player: &Arc<Player>) -> DamageSource {
    DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(player) as SharedEntity)
}

#[test]
fn saving_keeps_the_state_and_the_scute_timer() {
    let fixture = field("armadillo_saving");
    let world = &fixture.world;
    let saved = spawn_armadillo(world, on_floor(4.5, 4.5));
    let mut source = NbtCompound::new();
    source.insert(STATE_TAG, "scared");
    source.insert(SCUTE_TIME_TAG, SAVED_SCUTE_TIME);
    load(saved.as_ref(), &source);
    assert_eq!(saved.state(), ArmadilloState::Scared);

    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    assert_eq!(
        nbt.string(STATE_TAG)
            .map(|state| state.to_str().into_owned()),
        Some("scared".to_owned())
    );
    assert_eq!(nbt.int(SCUTE_TIME_TAG), Some(SAVED_SCUTE_TIME));

    let loaded = spawn_armadillo(world, on_floor(8.5, 8.5));
    load(loaded.as_ref(), &nbt);
    assert_eq!(loaded.state(), ArmadilloState::Scared);
    let mut resaved = NbtCompound::new();
    loaded.save_additional(&mut resaved);
    assert_eq!(resaved.int(SCUTE_TIME_TAG), Some(SAVED_SCUTE_TIME));
}

#[test]
fn a_save_without_armadillo_fields_loads_idle_with_a_fresh_scute_timer() {
    let fixture = field("armadillo_saving_defaults");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.switch_to_state(ArmadilloState::Rolling);
    let mut source = NbtCompound::new();
    source.insert(STATE_TAG, "no_such_state");

    load(armadillo.as_ref(), &source);

    assert_eq!(armadillo.state(), ArmadilloState::Idle);
    let mut nbt = NbtCompound::new();
    armadillo.save_additional(&mut nbt);
    let scute_time = nbt.int(SCUTE_TIME_TAG).expect("the scute timer is saved");
    assert!(
        (MIN_SCUTE_TIME..MAX_SCUTE_TIME).contains(&scute_time),
        "a new armadillo picks five to ten minutes: {scute_time}"
    );
}

#[test]
fn new_armadillos_shed_their_first_scute_five_to_ten_minutes_in() {
    let fixture = field("armadillo_scute_timer_range");
    let world = &fixture.world;
    let timers: Vec<i32> = (0..SCUTE_TIMER_SAMPLES)
        .map(|_| {
            let armadillo = ArmadilloEntity::new(
                &vanilla_entities::ARMADILLO,
                next_entity_id(),
                on_floor(4.5, 4.5),
                Arc::downgrade(world),
            );
            let mut nbt = NbtCompound::new();
            armadillo.save_additional(&mut nbt);
            nbt.int(SCUTE_TIME_TAG).expect("the scute timer is saved")
        })
        .collect();

    assert!(
        timers
            .iter()
            .all(|time| (MIN_SCUTE_TIME..MAX_SCUTE_TIME).contains(time)),
        "{timers:?}"
    );
    let (Some(&shortest), Some(&longest)) = (timers.iter().min(), timers.iter().max()) else {
        panic!("timers were sampled");
    };
    assert!(
        shortest < MIN_SCUTE_TIME + SCUTE_TIMER_SLACK
            && longest >= MAX_SCUTE_TIME - SCUTE_TIMER_SLACK,
        "the whole range is used: {shortest}..={longest}"
    );
}

#[test]
fn the_state_syncs_with_vanilla_network_ids() {
    let fixture = field("armadillo_state_ids");
    let armadillo = spawn_armadillo(&fixture.world, on_floor(4.5, 4.5));
    let synced = armadillo.synced_data().expect("armadillos sync data");
    let _ = synced.pack_dirty();
    for (state, network_id) in [
        (ArmadilloState::Rolling, 1),
        (ArmadilloState::Scared, 2),
        (ArmadilloState::Unrolling, 3),
        (ArmadilloState::Idle, 0),
    ] {
        armadillo.switch_to_state(state);
        let value = synced
            .pack_dirty()
            .unwrap_or_default()
            .into_iter()
            .find(|value| matches!(value.value, EntityData::ArmadilloState(_)))
            .expect("the state is synced");
        let mut bytes = Vec::new();
        value.write_to(&mut bytes).expect("the state encodes");
        assert_eq!(bytes.last(), Some(&network_id), "{state:?}");
    }
}

#[test]
fn danger_is_saved_with_the_brain() {
    let fixture = field("armadillo_brain_saving");
    let world = &fixture.world;
    let saved = spawn_armadillo(world, on_floor(4.5, 4.5));
    saved.living_base().brain().set_memory_with_expiry(
        &memory::DANGER_DETECTED_RECENTLY,
        true,
        DANGER_MEMORY_TICKS,
    );
    let mut nbt = NbtCompound::new();
    saved.save_persistent_living_data(&mut nbt);

    let loaded = spawn_armadillo(world, on_floor(8.5, 8.5));
    load_persistent(loaded.as_ref(), &nbt);

    let brain = loaded.living_base().brain();
    assert_eq!(
        brain.get_memory(&memory::DANGER_DETECTED_RECENTLY),
        Some(true)
    );
    assert_eq!(
        brain.time_until_expiry(&memory::DANGER_DETECTED_RECENTLY),
        Some(DANGER_MEMORY_TICKS)
    );
}

#[test]
fn armadillos_spawn_on_lit_badlands_and_savanna_ground() {
    let fixture = field("armadillo_spawn_rule");
    let world = &fixture.world;
    let check = |pos: BlockPos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::ARMADILLO,
            world,
            EntitySpawnReason::Natural,
            pos,
            &mut legacy_random(0),
        )
    };
    assert!(check(BlockPos::new(3, FLOOR_Y + 1, 3)), "on grass");
    for (x, block) in [
        (4, &vanilla_blocks::RED_SAND),
        (5, &vanilla_blocks::COARSE_DIRT),
        (6, &vanilla_blocks::TERRACOTTA),
        (7, &vanilla_blocks::ORANGE_TERRACOTTA),
    ] {
        set(world, BlockPos::new(x, FLOOR_Y, 3), block);
        assert!(check(BlockPos::new(x, FLOOR_Y + 1, 3)), "on {}", block.key);
    }
    set(world, BlockPos::new(8, FLOOR_Y, 3), &vanilla_blocks::STONE);
    assert!(!check(BlockPos::new(8, FLOOR_Y + 1, 3)), "not on stone");
    assert!(
        !check(BlockPos::new(3, FLOOR_Y + 2, 3)),
        "only directly on the ground"
    );
}

#[test]
fn armadillos_do_not_spawn_in_the_dark() {
    let fixture = field("armadillo_spawn_rule_dark");
    let world = &fixture.world;
    let pos = BlockPos::new(3, FLOOR_Y + 1, 3);
    darken(world, pos);

    assert!(!SpawnPlacements::check_spawn_rules(
        &vanilla_entities::ARMADILLO,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut legacy_random(0),
    ));
}

#[test]
fn the_armadillo_factory_makes_armadillos() {
    let fixture = field("armadillo_factory");
    let world = &fixture.world;
    let entity = ENTITIES
        .create(
            &vanilla_entities::ARMADILLO,
            on_floor(4.5, 4.5),
            Arc::downgrade(world),
        )
        .expect("armadillos have a factory");
    assert!(entity.downcast_ref::<ArmadilloEntity>().is_some());
}

#[test]
fn a_rolled_up_armadillo_takes_reduced_damage() {
    let fixture = field("armadillo_reduced_damage");
    let world = &fixture.world;
    let generic = DamageSource::environment(&vanilla_damage_types::GENERIC);

    let open = spawn_armadillo(world, on_floor(4.5, 4.5));
    let full_health = open.get_health();
    assert!(open.hurt_server(world, &generic, HIT));
    assert!((full_health - open.get_health() - HIT).abs() < f32::EPSILON);

    let rolled = spawn_armadillo(world, on_floor(8.5, 8.5));
    rolled.switch_to_state(ArmadilloState::Scared);
    assert!(rolled.hurt_server(world, &generic, HIT));
    assert!(
        (full_health - rolled.get_health() - REDUCED_HIT).abs() < f32::EPSILON,
        "health {}",
        rolled.get_health()
    );
}

#[test]
fn an_attack_rolls_the_armadillo_up_and_marks_danger() {
    let fixture = field("armadillo_attacked");
    let world = &fixture.world;
    let player = spawn_player(world, "Attacker", on_floor(10.5, 4.5));
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.set_in_love(Some(&player));

    assert!(armadillo.hurt_server(world, &player_attack(&player), 1.0));

    assert_eq!(armadillo.state(), ArmadilloState::Rolling);
    assert!(!armadillo.is_in_love(), "rolling up ends the love mode");
    let brain = armadillo.living_base().brain();
    assert_eq!(
        brain.time_until_expiry(&memory::DANGER_DETECTED_RECENTLY),
        Some(DANGER_MEMORY_TICKS)
    );
    assert!(
        !armadillo.is_panicking(),
        "an attack is no environmental panic cause"
    );
}

#[test]
fn an_attack_does_not_roll_up_an_armadillo_that_cannot_stay_rolled_up() {
    let fixture = field("armadillo_attacked_swimming");
    let world = &fixture.world;
    let player = spawn_player(world, "Attacker", on_floor(10.5, 4.5));
    for z in 3..=5 {
        set(
            world,
            BlockPos::new(4, FLOOR_Y + 1, z),
            &vanilla_blocks::WATER,
        );
    }
    let swimmer = spawn_armadillo(world, on_floor(4.5, 4.5));
    swimmer.refresh_fluid_contact();
    assert!(swimmer.is_in_water());

    assert!(swimmer.hurt_server(world, &player_attack(&player), 1.0));

    assert!(!swimmer.can_stay_rolled_up());
    assert_eq!(swimmer.state(), ArmadilloState::Idle);
    assert!(
        swimmer
            .living_base()
            .brain()
            .has_memory_value(&memory::DANGER_DETECTED_RECENTLY),
        "the danger is still noticed"
    );
}

#[test]
fn leashed_or_riding_armadillos_cannot_stay_rolled_up() {
    let fixture = field("armadillo_cannot_stay_rolled_up");
    let world = &fixture.world;
    let player = spawn_player(world, "Keeper", on_floor(10.5, 4.5));
    let leashed = spawn_armadillo(world, on_floor(4.5, 4.5));
    assert!(leashed.can_stay_rolled_up());
    let holder: SharedEntity = Arc::clone(&player) as SharedEntity;
    assert!(leashed.set_leashed_to(&holder));
    assert!(!leashed.can_stay_rolled_up(), "leashed");

    let rider = spawn_armadillo(world, on_floor(8.5, 8.5));
    let minecart: SharedEntity = Arc::new(MinecartEntity::new(
        &vanilla_entities::MINECART,
        next_entity_id(),
        on_floor(8.5, 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&minecart))
        .expect("the minecart attaches to the loaded chunk");
    assert!(rider.start_riding(&minecart));
    assert!(!rider.can_stay_rolled_up(), "riding");
}

#[test]
fn environmental_panic_damage_unrolls_the_armadillo() {
    let fixture = field("armadillo_environmental_panic");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.switch_to_state(ArmadilloState::Scared);

    assert!(armadillo.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::CACTUS),
        HIT
    ));

    assert_eq!(armadillo.state(), ArmadilloState::Idle);
}

#[test]
fn a_rolled_up_armadillo_sounds_muffled_and_keeps_quiet() {
    let fixture = field("armadillo_sounds");
    let armadillo = spawn_armadillo(&fixture.world, on_floor(4.5, 4.5));
    let generic = DamageSource::environment(&vanilla_damage_types::GENERIC);
    assert_eq!(
        armadillo.hurt_sound(&generic).map(|sound| &sound.key),
        Some(&sound_events::ENTITY_ARMADILLO_HURT.key)
    );
    assert_eq!(
        armadillo.ambient_sound().map(|sound| &sound.key),
        Some(&sound_events::ENTITY_ARMADILLO_AMBIENT.key)
    );

    armadillo.switch_to_state(ArmadilloState::Unrolling);
    assert_eq!(
        armadillo.hurt_sound(&generic).map(|sound| &sound.key),
        Some(&sound_events::ENTITY_ARMADILLO_HURT_REDUCED.key)
    );
    assert!(armadillo.ambient_sound().is_none());
}

#[test]
fn a_rolled_up_armadillo_keeps_its_head_straight() {
    let fixture = field("armadillo_head");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.set_y_body_rot(0.0);
    armadillo.set_y_head_rot(30.0);
    assert!((Mob::max_head_y_rot(armadillo.as_ref()) - MAX_HEAD_Y_ROT).abs() < f32::EPSILON);

    armadillo.living_base().brain().set_memory_with_expiry(
        &memory::DANGER_DETECTED_RECENTLY,
        true,
        DANGER_MEMORY_TICKS,
    );
    armadillo.switch_to_state(ArmadilloState::Scared);
    tick(world, &[&armadillo]);

    assert_eq!(armadillo.state(), ArmadilloState::Scared);
    assert!(Mob::max_head_y_rot(armadillo.as_ref()).abs() < f32::EPSILON);
    let body = armadillo.y_body_rot();
    assert!(
        (armadillo.y_head_rot() - body).abs() < f32::EPSILON,
        "head {} body {body}",
        armadillo.y_head_rot()
    );
}

#[test]
fn baby_armadillos_are_smaller() {
    let fixture = field("armadillo_baby");
    let armadillo = spawn_armadillo(&fixture.world, on_floor(4.5, 4.5));
    AgeableMob::set_age(armadillo.as_ref(), BABY_AGE);

    let dimensions = armadillo.base().dimensions();
    assert!((dimensions.width - BABY_WIDTH).abs() < 1e-6);
    assert!((dimensions.height - BABY_HEIGHT).abs() < 1e-6);
    assert!((dimensions.eye_height - BABY_EYE_HEIGHT).abs() < f32::EPSILON);
    assert!((armadillo.get_age_scale() - BABY_SCALE).abs() < f32::EPSILON);
}
