//! Attribute rolls and their inheritance (vanilla `createOffspringAttribute`).

use steel_registry::attribute::AttributeRef;
use steel_registry::{HorseVariant, vanilla_attributes, vanilla_entities};
use steel_utils::Downcast as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::{DonkeyEntity, HorseEntity, Markings, MuleEntity};
use super::{field, on_floor, spawn};
use crate::entity::LivingEntity;
use crate::entity::abstract_horse::{
    JUMP_STRENGTH_RANGE, MAX_HEALTH_RANGE, MOVEMENT_SPEED_RANGE, create_offspring_attribute,
    generate_jump_strength, generate_max_health, generate_speed,
};

const SEEDS: u64 = 512;
/// Vanilla `BREEDING_CROSS_FACTOR`, spelled out so a changed constant shows.
const VANILLA_CROSS_FACTOR: f64 = 0.15;

fn base(mob: &dyn LivingEntity, attribute: AttributeRef) -> f64 {
    mob.attributes()
        .lock()
        .get_base_value(attribute)
        .expect("horses have the attribute")
}

#[test]
fn rolled_attributes_span_vanilla_ranges() {
    // Vanilla `MIN_*`/`MAX_*`: 15..30 health, (float) 0.1125..0.3375 speed and
    // (float) 0.4..1.0 jump strength.
    assert_eq!((MAX_HEALTH_RANGE.min, MAX_HEALTH_RANGE.max), (15.0, 30.0));
    assert_eq!(MOVEMENT_SPEED_RANGE.min, f64::from(0.1125_f32));
    assert_eq!(MOVEMENT_SPEED_RANGE.max, f64::from(0.3375_f32));
    assert_eq!(JUMP_STRENGTH_RANGE.min, f64::from(0.4_f32));
    assert_eq!(JUMP_STRENGTH_RANGE.max, 1.0);

    let (mut lowest_health, mut highest_health) = (f32::MAX, f32::MIN);
    let mut random = LegacyRandom::from_seed(0);
    for _ in 0..SEEDS * 4 {
        let health = generate_max_health(&mut random);
        let speed = generate_speed(&mut random);
        let jump = generate_jump_strength(&mut random);
        assert!(health.fract() == 0.0, "health rolls whole points");
        lowest_health = lowest_health.min(health);
        highest_health = highest_health.max(health);
        assert!((MOVEMENT_SPEED_RANGE.min..=MOVEMENT_SPEED_RANGE.max).contains(&speed));
        assert!((f64::from(0.4_f32)..=1.0).contains(&jump));
    }
    assert_eq!((lowest_health, highest_health), (15.0, 30.0));
}

#[test]
fn offspring_values_blend_both_parents_with_three_draws() {
    for seed in 0..SEEDS {
        let mut random = LegacyRandom::from_seed(seed);
        let value = create_offspring_attribute(20.0, 26.0, 15.0, 30.0, &mut random)
            .expect("the health range is valid");

        let mut replay = LegacyRandom::from_seed(seed);
        let quality = (replay.next_f64() + replay.next_f64() + replay.next_f64()) / 3.0 - 0.5;
        let margin = VANILLA_CROSS_FACTOR * 15.0;
        let expected = 23.0 + (6.0 + margin * 2.0) * quality;
        assert_eq!(value, expected, "seed {seed}");
        assert!((15.0..=30.0).contains(&value));
    }
}

#[test]
fn offspring_values_fold_back_into_the_range() {
    let margin = VANILLA_CROSS_FACTOR * 15.0;
    let (mut folded_high, mut folded_low) = (false, false);
    for seed in 0..SEEDS {
        let mut random = LegacyRandom::from_seed(seed);
        let high = create_offspring_attribute(40.0, 30.0, 15.0, 30.0, &mut random)
            .expect("the range is valid");
        assert!(
            (30.0 - margin..=30.0).contains(&high),
            "clamped parents stay near the top"
        );
        folded_high |= high < 30.0 - margin / 2.0;

        let mut random = LegacyRandom::from_seed(seed);
        let low = create_offspring_attribute(15.0, 15.0, 15.0, 30.0, &mut random)
            .expect("the range is valid");
        assert!((15.0..=15.0 + margin).contains(&low));
        folded_low |= low > 15.0 + margin / 2.0;
    }
    assert!(folded_high && folded_low, "rolls past an edge fold back");
    assert!(
        create_offspring_attribute(1.0, 1.0, 2.0, 2.0, &mut LegacyRandom::from_seed(0)).is_none(),
        "an empty range is rejected like vanilla's exception"
    );
}

#[test]
fn foals_inherit_coat_markings_then_health_jump_and_speed_in_draw_order() {
    let fixture = field("horse_inheritance");
    let world = &fixture.world;
    let mother = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let father = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(3, 0),
    );
    mother.set_variant_and_markings(HorseVariant::Black, Markings::WhiteDots);
    father.set_variant_and_markings(HorseVariant::Creamy, Markings::None);
    for (horse, health, speed, jump) in [(&mother, 20.0, 0.2, 0.5), (&father, 28.0, 0.3, 0.9)] {
        let mut attributes = horse.attributes().lock();
        attributes.set_base_value(vanilla_attributes::MAX_HEALTH, health);
        attributes.set_base_value(vanilla_attributes::MOVEMENT_SPEED, speed);
        attributes.set_base_value(vanilla_attributes::JUMP_STRENGTH, jump);
    }

    let (mut saw_mother_coat, mut saw_father_coat) = (false, false);
    for seed in 0..64 {
        let foal = mother
            .breed_offspring_with(world, father.as_ref(), &mut LegacyRandom::from_seed(seed))
            .expect("horses breed horses");
        let foal = foal.downcast_ref::<HorseEntity>().expect("a horse foal");

        let mut replay = LegacyRandom::from_seed(seed);
        let coat_roll = replay.next_i32_bounded(9);
        let variant = match coat_roll {
            0..4 => HorseVariant::Black,
            4..8 => HorseVariant::Creamy,
            _ => HorseVariant::VALUES[replay.next_i32_bounded(7) as usize],
        };
        let markings = match replay.next_i32_bounded(5) {
            0..2 => Markings::WhiteDots,
            2..4 => Markings::None,
            _ => Markings::VALUES[replay.next_i32_bounded(5) as usize],
        };
        assert_eq!(
            (foal.variant(), foal.markings()),
            (variant, markings),
            "seed {seed}"
        );
        saw_mother_coat |= coat_roll < 4;
        saw_father_coat |= (4..8).contains(&coat_roll);

        let health = create_offspring_attribute(20.0, 28.0, 15.0, 30.0, &mut replay);
        let jump = create_offspring_attribute(
            0.5,
            0.9,
            JUMP_STRENGTH_RANGE.min,
            JUMP_STRENGTH_RANGE.max,
            &mut replay,
        );
        let speed = create_offspring_attribute(
            0.2,
            0.3,
            MOVEMENT_SPEED_RANGE.min,
            MOVEMENT_SPEED_RANGE.max,
            &mut replay,
        );
        assert_eq!(Some(base(foal, vanilla_attributes::MAX_HEALTH)), health);
        assert_eq!(Some(base(foal, vanilla_attributes::JUMP_STRENGTH)), jump);
        assert_eq!(Some(base(foal, vanilla_attributes::MOVEMENT_SPEED)), speed);
    }
    assert!(saw_mother_coat && saw_father_coat);
}

#[test]
fn horse_and_donkey_crosses_make_mules_that_inherit_attributes() {
    let fixture = field("horse_mule_cross");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(3, 0),
    );
    for mob in [horse.as_ref() as &dyn LivingEntity, donkey.as_ref()] {
        mob.attributes()
            .lock()
            .set_base_value(vanilla_attributes::MAX_HEALTH, 30.0);
    }

    let mule = horse
        .breed_offspring_with(world, donkey.as_ref(), &mut LegacyRandom::from_seed(7))
        .expect("a horse and a donkey breed");
    let mule = mule
        .downcast_ref::<MuleEntity>()
        .expect("the foal is a mule");
    let mut replay = LegacyRandom::from_seed(7);
    assert_eq!(
        Some(base(mule, vanilla_attributes::MAX_HEALTH)),
        create_offspring_attribute(30.0, 30.0, 15.0, 30.0, &mut replay)
    );

    let other_mule = donkey
        .breed_offspring_with(world, horse.as_ref(), &mut LegacyRandom::from_seed(7))
        .expect("a donkey and a horse breed");
    assert!(other_mule.downcast_ref::<MuleEntity>().is_some());
    let foal = donkey
        .breed_offspring_with(world, donkey.as_ref(), &mut LegacyRandom::from_seed(7))
        .expect("donkeys breed donkeys");
    assert!(foal.downcast_ref::<DonkeyEntity>().is_some());
}
