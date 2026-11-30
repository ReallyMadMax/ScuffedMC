//! Saving, spawning, the screaming variant, horns, dimensions and the factory.

use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::data_components::vanilla_components::INSTRUMENT;
use steel_registry::entity_data::EntityPose;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items,
};
use steel_utils::random::Random as _;
use steel_utils::{BlockPos, Downcast as _};
use uuid::Uuid;

use super::{FLOOR_Y, darken, field, items_near, load, load_persistent, on_floor, set, spawn_goat};
use crate::entity::ai::brain::memory;
use crate::entity::base::{EntityBaseSaveData, EntityFireFreezeState};
use crate::entity::damage::DamageSource;
use crate::entity::entities::GoatEntity;
use crate::entity::entities::ItemEntity;
use crate::entity::{
    AgeableMob, ENTITIES, Entity, EntityBaseLoad, EntitySpawnReason, LivingEntity, Mob,
    SpawnPlacements, next_entity_id,
};
use crate::test_support::{legacy_random, legacy_random_where};
use crate::world::World;

const IS_SCREAMING_TAG: &str = "IsScreamingGoat";
const HAS_LEFT_HORN_TAG: &str = "HasLeftHorn";
const HAS_RIGHT_HORN_TAG: &str = "HasRightHorn";
/// Vanilla `Goat.BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.45;
const BABY_HEIGHT: f32 = 0.65;
const BABY_EYE_HEIGHT: f32 = 0.593_75;
/// Vanilla `Goat.BABY_SCALE`.
const BABY_SCALE: f32 = 0.55;
/// Vanilla `LONG_JUMPING_DIMENSION_SCALE_FACTOR`.
const LONG_JUMPING_SCALE: f32 = 0.7;
const BABY_AGE: i32 = -24_000;
/// Vanilla `ADULT_ATTACK_DAMAGE` and `BABY_ATTACK_DAMAGE`.
const ADULT_ATTACK_DAMAGE: f64 = 2.0;
const BABY_ATTACK_DAMAGE: f64 = 1.0;
/// Vanilla `getMaxHeadYRot`, in degrees.
const MAX_HEAD_Y_ROT: f32 = 15.0;
/// Vanilla `TIME_BETWEEN_LONG_JUMPS` and `TIME_BETWEEN_RAMS`, in ticks.
const MIN_LONG_JUMP_COOLDOWN: i32 = 600;
const MAX_LONG_JUMP_COOLDOWN: i32 = 1200;
const MIN_RAM_COOLDOWN: i32 = 600;
const MAX_RAM_COOLDOWN: i32 = 6000;
const SAVED_RAM_COOLDOWN: i32 = 4321;
/// Seeded spawn rolls tried for every finalize-spawn outcome to show up.
const SPAWN_ROLLS: u64 = 400;

/// UUIDs whose vanilla `hashCode` seeds a horn pick of each index of the goat horn tags,
/// computed with Java's `UUID.hashCode` and `java.util.Random`.
///
/// The last four hash negative, so their seeds need the hash sign-extended.
const HORN_PICKS: [(u128, usize); 8] = [
    (0x6513_270e_269e_0d37_f2a7_4de4_52e6_b438, 0),
    (0x36f6_75cc_81e7_4ef5_e8e2_5d94_0ed9_0475, 1),
    (0x90c1_92cf_d3ac_94af_0f21_ddb6_6cad_4a26, 2),
    (0x9531_985d_5d9d_c9f8_1818_e811_892f_902b, 3),
    (0xdd44_fd36_4511_4889_001e_dc8e_367e_5d6d, 0),
    (0x2fa9_1425_cb00_8853_9d2c_67ed_a13f_fe79, 1),
    (0xe3ef_f9c0_cf44_dd3f_89e7_d15f_1736_2f25, 2),
    (0x623d_8eb7_a4ca_83b2_6b52_b08d_2187_0f0b, 3),
];
/// Vanilla's `regular_goat_horns` and `screaming_goat_horns` tags, in tag order.
const REGULAR_HORNS: [&str; 4] = [
    "ponder_goat_horn",
    "sing_goat_horn",
    "seek_goat_horn",
    "feel_goat_horn",
];
const SCREAMING_HORNS: [&str; 4] = [
    "admire_goat_horn",
    "call_goat_horn",
    "yearn_goat_horn",
    "dream_goat_horn",
];

fn goat_with_uuid(world: &Arc<World>, uuid: Uuid) -> GoatEntity {
    GoatEntity::from_saved(
        &vanilla_entities::GOAT,
        EntityBaseLoad {
            id: next_entity_id(),
            position: on_floor(4.5, 4.5),
            uuid,
            velocity: DVec3::ZERO,
            rotation: (0.0, 0.0),
            fall_distance: 0.0,
            fire_freeze: EntityFireFreezeState::new(),
            on_ground: true,
            save_data: EntityBaseSaveData::new(),
            world: Arc::downgrade(world),
        },
    )
}

fn instrument_of(horn: &ItemStack) -> String {
    assert!(horn.is(&vanilla_items::GOAT_HORN));
    horn.get(INSTRUMENT)
        .and_then(|component| component.instrument().as_reference())
        .map(|instrument| instrument.key.path.to_string())
        .expect("the horn has an instrument")
}

#[test]
fn saving_keeps_the_screaming_variant_and_the_horns() {
    let fixture = field("goat_saving");
    let world = &fixture.world;
    let saved = spawn_goat(world, on_floor(4.5, 4.5));
    saved.set_screaming_goat(true);
    assert!(saved.drop_horn());
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    assert_eq!(nbt.byte(IS_SCREAMING_TAG), Some(1));
    assert_eq!(
        (nbt.byte(HAS_LEFT_HORN_TAG), nbt.byte(HAS_RIGHT_HORN_TAG)),
        (
            Some(i8::from(saved.has_left_horn())),
            Some(i8::from(saved.has_right_horn()))
        )
    );

    let loaded = spawn_goat(world, on_floor(8.5, 8.5));
    load(loaded.as_ref(), &nbt);
    assert!(loaded.is_screaming_goat());
    assert_eq!(loaded.has_left_horn(), saved.has_left_horn());
    assert_eq!(loaded.has_right_horn(), saved.has_right_horn());
    assert_ne!(loaded.has_left_horn(), loaded.has_right_horn());
}

#[test]
fn a_save_without_goat_fields_loads_a_regular_goat_with_both_horns() {
    let fixture = field("goat_saving_defaults");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    goat.set_screaming_goat(true);
    assert!(goat.drop_horn());

    load(goat.as_ref(), &NbtCompound::new());

    assert!(!goat.is_screaming_goat());
    assert!(goat.has_left_horn() && goat.has_right_horn());
}

#[test]
fn ram_and_jump_cooldowns_are_saved_with_the_brain() {
    let fixture = field("goat_brain_saving");
    let world = &fixture.world;
    let saved = spawn_goat(world, on_floor(4.5, 4.5));
    let brain = saved.living_base().brain();
    brain.set_memory(&memory::RAM_COOLDOWN_TICKS, SAVED_RAM_COOLDOWN);
    brain.set_memory(&memory::LONG_JUMP_COOLDOWN_TICKS, MIN_LONG_JUMP_COOLDOWN);
    let mut nbt = NbtCompound::new();
    saved.save_persistent_living_data(&mut nbt);

    let loaded = spawn_goat(world, on_floor(8.5, 8.5));
    load_persistent(loaded.as_ref(), &nbt);

    let brain = loaded.living_base().brain();
    assert_eq!(
        brain.get_memory(&memory::RAM_COOLDOWN_TICKS),
        Some(SAVED_RAM_COOLDOWN)
    );
    assert_eq!(
        brain.get_memory(&memory::LONG_JUMP_COOLDOWN_TICKS),
        Some(MIN_LONG_JUMP_COOLDOWN)
    );
}

#[test]
fn goats_spawn_on_lit_mountain_ground() {
    let fixture = field("goat_spawn_rule");
    let world = &fixture.world;
    let check = |pos: BlockPos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::GOAT,
            world,
            EntitySpawnReason::Natural,
            pos,
            &mut legacy_random(0),
        )
    };
    assert!(check(BlockPos::new(3, FLOOR_Y + 1, 3)), "on grass");
    for (x, block) in [
        (4, &vanilla_blocks::STONE),
        (5, &vanilla_blocks::SNOW_BLOCK),
        (6, &vanilla_blocks::PACKED_ICE),
        (7, &vanilla_blocks::GRAVEL),
    ] {
        set(world, BlockPos::new(x, FLOOR_Y, 3), block);
        assert!(check(BlockPos::new(x, FLOOR_Y + 1, 3)), "on {}", block.key);
    }
    set(world, BlockPos::new(8, FLOOR_Y, 3), &vanilla_blocks::SAND);
    assert!(!check(BlockPos::new(8, FLOOR_Y + 1, 3)), "not on sand");
    assert!(
        !check(BlockPos::new(3, FLOOR_Y + 2, 3)),
        "only directly on the ground"
    );
}

#[test]
fn goats_do_not_spawn_in_the_dark() {
    let fixture = field("goat_spawn_rule_dark");
    let world = &fixture.world;
    let pos = BlockPos::new(3, FLOOR_Y + 1, 3);
    darken(world, pos);

    assert!(!SpawnPlacements::check_spawn_rules(
        &vanilla_entities::GOAT,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut legacy_random(0),
    ));
}

#[test]
fn the_goat_factory_makes_goats() {
    let fixture = field("goat_factory");
    let world = &fixture.world;
    let entity = ENTITIES
        .create(
            &vanilla_entities::GOAT,
            on_floor(4.5, 4.5),
            Arc::downgrade(world),
        )
        .expect("goats have a factory");
    assert!(entity.downcast_ref::<GoatEntity>().is_some());
}

#[test]
fn spawning_rolls_the_screamer_the_missing_horn_and_the_cooldowns() {
    let fixture = field("goat_finalize_spawn");
    let world = &fixture.world;
    let (mut screamers, mut one_horned) = (0, 0);
    for seed in 0..SPAWN_ROLLS {
        let goat = GoatEntity::new(
            &vanilla_entities::GOAT,
            next_entity_id(),
            on_floor(4.5, 4.5),
            Arc::downgrade(world),
        );
        goat.finalize_goat_spawn(&mut legacy_random(seed));

        let brain = goat.living_base().brain();
        let jump = brain
            .get_memory(&memory::LONG_JUMP_COOLDOWN_TICKS)
            .expect("a jump cooldown");
        let ram = brain
            .get_memory(&memory::RAM_COOLDOWN_TICKS)
            .expect("a ram cooldown");
        assert!((MIN_LONG_JUMP_COOLDOWN..=MAX_LONG_JUMP_COOLDOWN).contains(&jump));
        assert!((MIN_RAM_COOLDOWN..=MAX_RAM_COOLDOWN).contains(&ram));
        screamers += i32::from(goat.is_screaming_goat());
        one_horned += i32::from(goat.has_left_horn() != goat.has_right_horn());
        assert!(goat.has_left_horn() || goat.has_right_horn());
    }
    assert!(
        (1..40).contains(&screamers),
        "two in a hundred scream: {screamers}"
    );
    assert!(
        (10..80).contains(&one_horned),
        "one in ten loses a horn: {one_horned}"
    );
}

#[test]
fn a_seeded_spawn_roll_matches_vanilla() {
    let fixture = field("goat_finalize_spawn_seeded");
    let world = &fixture.world;
    // Vanilla draws: the jump cooldown, the ram cooldown, the screaming roll, then for
    // adults the horn roll and its side.
    let mut rolls = legacy_random_where(|random| {
        let _ = random.next_i32_bounded(601);
        let _ = random.next_i32_bounded(5401);
        random.next_f64() < 0.02 && random.next_f32() < 0.1 && random.next_bool()
    });
    let goat = GoatEntity::new(
        &vanilla_entities::GOAT,
        next_entity_id(),
        on_floor(4.5, 4.5),
        Arc::downgrade(world),
    );

    goat.finalize_goat_spawn(&mut rolls);

    assert!(goat.is_screaming_goat());
    assert!(!goat.has_left_horn(), "the left horn is the one lost");
    assert!(goat.has_right_horn());
}

#[test]
fn a_kid_spawns_with_both_horns_whatever_the_roll() {
    let fixture = field("goat_finalize_spawn_kid");
    let world = &fixture.world;
    // The rolls that cost an adult its left horn.
    let mut rolls = legacy_random_where(|random| {
        let _ = random.next_i32_bounded(601);
        let _ = random.next_i32_bounded(5401);
        let _ = random.next_f64();
        random.next_f32() < 0.1 && random.next_bool()
    });
    let kid = GoatEntity::new(
        &vanilla_entities::GOAT,
        next_entity_id(),
        on_floor(4.5, 4.5),
        Arc::downgrade(world),
    );
    AgeableMob::set_age(&kid, BABY_AGE);

    kid.finalize_goat_spawn(&mut rolls);

    assert!(kid.has_left_horn() && kid.has_right_horn());
}

#[test]
fn a_one_horned_goat_loses_its_other_horn() {
    let fixture = field("goat_horn_drop_last");
    let world = &fixture.world;
    for (missing, kept) in [
        (HAS_LEFT_HORN_TAG, HAS_RIGHT_HORN_TAG),
        (HAS_RIGHT_HORN_TAG, HAS_LEFT_HORN_TAG),
    ] {
        let goat = spawn_goat(world, on_floor(4.5, 4.5));
        let mut nbt = NbtCompound::new();
        nbt.insert(missing, false);
        load(goat.as_ref(), &nbt);
        let horn = |tag: &str| {
            if tag == HAS_LEFT_HORN_TAG {
                goat.has_left_horn()
            } else {
                goat.has_right_horn()
            }
        };
        assert!(horn(kept) && !horn(missing));

        assert!(goat.drop_horn());

        assert!(
            !goat.has_left_horn() && !goat.has_right_horn(),
            "{kept} snapped"
        );
    }
}

#[test]
fn goat_horns_play_an_instrument_picked_by_the_goats_uuid() {
    let fixture = field("goat_horn_instrument");
    let world = &fixture.world;
    for (uuid, index) in HORN_PICKS {
        let goat = goat_with_uuid(world, Uuid::from_u128(uuid));
        assert_eq!(instrument_of(&goat.create_horn()), REGULAR_HORNS[index]);
        assert_eq!(
            instrument_of(&goat.create_horn()),
            REGULAR_HORNS[index],
            "the same goat always grows the same horn"
        );
        goat.set_screaming_goat(true);
        assert_eq!(instrument_of(&goat.create_horn()), SCREAMING_HORNS[index]);
    }
}

#[test]
fn dropping_horns_drops_one_at_a_time_until_none_are_left() {
    let fixture = field("goat_horn_drop");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let horns = || {
        items_near(world, goat.position())
            .iter()
            .filter(|item| item.is(&vanilla_items::GOAT_HORN))
            .count()
    };

    assert!(goat.drop_horn());
    assert_eq!(horns(), 1);
    assert_ne!(goat.has_left_horn(), goat.has_right_horn());
    assert!(goat.drop_horn());
    assert_eq!(horns(), 2);
    assert!(!goat.has_left_horn() && !goat.has_right_horn());
    assert!(!goat.drop_horn(), "no horn is left");
    assert_eq!(horns(), 2);

    let flung = super::dropped_items(world, goat.position());
    for item in flung {
        let item = item.downcast_ref::<ItemEntity>().expect("an item");
        let velocity = item.velocity();
        assert!(velocity.x.abs() <= 0.2 && velocity.z.abs() <= 0.2);
        assert!((0.3..=0.7).contains(&velocity.y), "{velocity}");
    }

    let baby = spawn_goat(world, on_floor(10.5, 10.5));
    AgeableMob::set_age(baby.as_ref(), BABY_AGE);
    assert!(!baby.drop_horn(), "kids have no horns to drop");
    assert!(baby.has_left_horn() && baby.has_right_horn());
}

#[test]
fn screaming_goats_sound_different() {
    let fixture = field("goat_sounds");
    let goat = spawn_goat(&fixture.world, on_floor(4.5, 4.5));
    let generic = DamageSource::environment(&vanilla_damage_types::GENERIC);
    let key = |sound: Option<SoundEventRef>| sound.map(|s| &s.key);

    assert_eq!(
        key(goat.ambient_sound()),
        Some(&sound_events::ENTITY_GOAT_AMBIENT.key)
    );
    assert_eq!(
        key(goat.hurt_sound(&generic)),
        Some(&sound_events::ENTITY_GOAT_HURT.key)
    );
    assert_eq!(
        key(goat.death_sound()),
        Some(&sound_events::ENTITY_GOAT_DEATH.key)
    );
    assert_eq!(
        &goat.milking_sound().key,
        &sound_events::ENTITY_GOAT_MILK.key
    );

    goat.set_screaming_goat(true);
    assert_eq!(
        key(goat.ambient_sound()),
        Some(&sound_events::ENTITY_GOAT_SCREAMING_AMBIENT.key)
    );
    assert_eq!(
        key(goat.hurt_sound(&generic)),
        Some(&sound_events::ENTITY_GOAT_SCREAMING_HURT.key)
    );
    assert_eq!(
        key(goat.death_sound()),
        Some(&sound_events::ENTITY_GOAT_SCREAMING_DEATH.key)
    );
    assert_eq!(
        &goat.milking_sound().key,
        &sound_events::ENTITY_GOAT_SCREAMING_MILK.key
    );
}

#[test]
fn goats_take_ten_less_fall_damage() {
    let fixture = field("goat_fall_damage");
    let goat = spawn_goat(&fixture.world, on_floor(4.5, 4.5));
    // Vanilla: fifteen blocks past the three safe ones would hurt for twelve.
    assert_eq!(goat.calculate_fall_damage(15.0, 1.0), 2);
    assert!(goat.calculate_fall_damage(10.0, 1.0) <= 0);
}

#[test]
fn kids_are_small_weak_and_long_jumps_crouch() {
    let fixture = field("goat_dimensions");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let attack_damage = |goat: &GoatEntity| {
        goat.attributes()
            .lock()
            .get_base_value(vanilla_attributes::ATTACK_DAMAGE)
    };
    assert_eq!(attack_damage(&goat), Some(ADULT_ATTACK_DAMAGE));
    let adult = goat.dimensions_for_pose(EntityPose::Standing);
    let jumping = goat.dimensions_for_pose(EntityPose::LongJumping);
    assert!((jumping.width - adult.width * LONG_JUMPING_SCALE).abs() < 1e-6);
    assert!((jumping.height - adult.height * LONG_JUMPING_SCALE).abs() < 1e-6);

    AgeableMob::set_age(goat.as_ref(), BABY_AGE);
    assert_eq!(attack_damage(&goat), Some(BABY_ATTACK_DAMAGE));
    let baby = goat.base().dimensions();
    assert!((baby.width - BABY_WIDTH).abs() < f32::EPSILON);
    assert!((baby.height - BABY_HEIGHT).abs() < f32::EPSILON);
    assert!((baby.eye_height - BABY_EYE_HEIGHT).abs() < f32::EPSILON);
    assert!((goat.get_age_scale() - BABY_SCALE).abs() < f32::EPSILON);

    AgeableMob::set_age(goat.as_ref(), 0);
    assert_eq!(attack_damage(&goat), Some(ADULT_ATTACK_DAMAGE));
}

#[test]
fn a_goat_turns_its_head_only_a_little_from_its_body() {
    let fixture = field("goat_head");
    let goat = spawn_goat(&fixture.world, on_floor(4.5, 4.5));
    goat.set_y_body_rot(10.0);

    goat.set_y_head_rot(40.0);
    assert!((goat.y_head_rot() - (10.0 + MAX_HEAD_Y_ROT)).abs() < f32::EPSILON);
    goat.set_y_head_rot(-20.0);
    assert!((goat.y_head_rot() - (10.0 - MAX_HEAD_Y_ROT)).abs() < f32::EPSILON);
    goat.set_y_head_rot(15.0);
    assert!((goat.y_head_rot() - 15.0).abs() < f32::EPSILON);
}
