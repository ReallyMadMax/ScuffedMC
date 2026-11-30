//! Vanilla `AbstractHorse` attribute rolls and breeding inheritance.

use steel_registry::attribute::AttributeRef;
use steel_registry::vanilla_attributes;
use steel_utils::random::Random;

/// Vanilla `generateMaxHealth`: the base before the two rolls, in health points.
const BASE_MAX_HEALTH: f32 = 15.0;
/// Vanilla `generateMaxHealth`: the bound of the first health roll.
const MAX_HEALTH_FIRST_ROLL_BOUND: i32 = 8;
/// Vanilla `generateMaxHealth`: the bound of the second health roll.
const MAX_HEALTH_SECOND_ROLL_BOUND: i32 = 9;
/// Vanilla `generateJumpStrength`: the base strength (a float literal).
const BASE_JUMP_STRENGTH: f32 = 0.4;
/// Vanilla `generateJumpStrength`: what each of the three rolls adds at most.
const JUMP_STRENGTH_PER_ROLL: f64 = 0.2;
/// Vanilla `generateSpeed`: the base before the rolls (a float literal).
const BASE_SPEED: f32 = 0.45;
/// Vanilla `generateSpeed`: what each of the three rolls adds at most.
const SPEED_PER_ROLL: f64 = 0.3;
/// Vanilla `generateSpeed`: the factor the sum is scaled by.
const SPEED_SCALE: f64 = 0.25;

/// Vanilla `BREEDING_CROSS_FACTOR`: how far past both parents, as a share of the whole
/// range, an offspring's value may land.
pub const BREEDING_CROSS_FACTOR: f64 = 0.15;

/// The lowest and highest values a rolled horse can have for one attribute, which bound
/// what offspring inherit (vanilla `MIN_*` and `MAX_*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttributeRange {
    /// Vanilla's `attributeRangeMin`.
    pub min: f64,
    /// Vanilla's `attributeRangeMax`.
    pub max: f64,
}

/// Vanilla `MIN_HEALTH` and `MAX_HEALTH`.
pub const MAX_HEALTH_RANGE: AttributeRange = AttributeRange {
    min: BASE_MAX_HEALTH as f64,
    max: (BASE_MAX_HEALTH
        + (MAX_HEALTH_FIRST_ROLL_BOUND - 1) as f32
        + (MAX_HEALTH_SECOND_ROLL_BOUND - 1) as f32) as f64,
};

/// Vanilla `MIN_JUMP_STRENGTH` and `MAX_JUMP_STRENGTH`, both narrowed to floats.
pub const JUMP_STRENGTH_RANGE: AttributeRange = AttributeRange {
    min: jump_strength_from_rolls(0.0, 0.0, 0.0) as f32 as f64,
    max: jump_strength_from_rolls(1.0, 1.0, 1.0) as f32 as f64,
};

/// Vanilla `MIN_MOVEMENT_SPEED` and `MAX_MOVEMENT_SPEED`, both narrowed to floats.
pub const MOVEMENT_SPEED_RANGE: AttributeRange = AttributeRange {
    min: speed_from_rolls(0.0, 0.0, 0.0) as f32 as f64,
    max: speed_from_rolls(1.0, 1.0, 1.0) as f32 as f64,
};

/// The attributes offspring inherit with their ranges, in vanilla
/// `setOffspringAttributes` order.
#[must_use]
pub fn inherited_attributes() -> [(AttributeRef, AttributeRange); 3] {
    [
        (vanilla_attributes::MAX_HEALTH, MAX_HEALTH_RANGE),
        (vanilla_attributes::JUMP_STRENGTH, JUMP_STRENGTH_RANGE),
        (vanilla_attributes::MOVEMENT_SPEED, MOVEMENT_SPEED_RANGE),
    ]
}

const fn jump_strength_from_rolls(first: f64, second: f64, third: f64) -> f64 {
    BASE_JUMP_STRENGTH as f64
        + first * JUMP_STRENGTH_PER_ROLL
        + second * JUMP_STRENGTH_PER_ROLL
        + third * JUMP_STRENGTH_PER_ROLL
}

const fn speed_from_rolls(first: f64, second: f64, third: f64) -> f64 {
    (BASE_SPEED as f64 + first * SPEED_PER_ROLL + second * SPEED_PER_ROLL + third * SPEED_PER_ROLL)
        * SPEED_SCALE
}

/// Vanilla `generateMaxHealth(random::nextInt)`.
pub fn generate_max_health(random: &mut impl Random) -> f32 {
    let first = random.next_i32_bounded(MAX_HEALTH_FIRST_ROLL_BOUND);
    let second = random.next_i32_bounded(MAX_HEALTH_SECOND_ROLL_BOUND);
    BASE_MAX_HEALTH + first as f32 + second as f32
}

/// Vanilla `generateJumpStrength(random::nextDouble)`.
pub fn generate_jump_strength(random: &mut impl Random) -> f64 {
    let first = random.next_f64();
    let second = random.next_f64();
    let third = random.next_f64();
    jump_strength_from_rolls(first, second, third)
}

/// Vanilla `generateSpeed(random::nextDouble)`.
pub fn generate_speed(random: &mut impl Random) -> f64 {
    let first = random.next_f64();
    let second = random.next_f64();
    let third = random.next_f64();
    speed_from_rolls(first, second, third)
}

/// Vanilla `createOffspringAttribute`: averages both parents' values, clamped into the
/// range, then strays from the average by up to their spread plus a cross margin on
/// each side, folding values that leave the range back into it.
///
/// Returns `None` for an empty or inverted range, where vanilla throws.
pub fn create_offspring_attribute(
    parent_a: f64,
    parent_b: f64,
    range_min: f64,
    range_max: f64,
    random: &mut impl Random,
) -> Option<f64> {
    if range_max <= range_min {
        return None;
    }
    let parent_a = parent_a.clamp(range_min, range_max);
    let parent_b = parent_b.clamp(range_min, range_max);
    let margin = BREEDING_CROSS_FACTOR * (range_max - range_min);
    let range = (parent_a - parent_b).abs() + margin * 2.0;
    let average = f64::midpoint(parent_a, parent_b);
    let baby_quality = (random.next_f64() + random.next_f64() + random.next_f64()) / 3.0 - 0.5;
    let value = average + range * baby_quality;
    Some(if value > range_max {
        range_max - (value - range_max)
    } else if value < range_min {
        range_min + (range_min - value)
    } else {
        value
    })
}
