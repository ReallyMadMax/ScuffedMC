//! Vanilla `HoglinBase`: the hoglin's and zoglin's tossing attack and baby size.

use glam::DVec3;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityAttachments, EntityDimensions};
use steel_registry::{vanilla_attributes, vanilla_damage_types};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::{LivingEntity, SharedEntity};
use crate::world::World;

/// Vanilla `HoglinBase.ATTACK_ANIMATION_DURATION`.
pub(crate) const ATTACK_ANIMATION_DURATION: i32 = 10;
/// Vanilla `HoglinBase.PROBABILITY_OF_SPAWNING_AS_BABY`.
pub(crate) const PROBABILITY_OF_SPAWNING_AS_BABY: f32 = 0.2;
/// Vanilla `BABY_ATTACK_DAMAGE` and the adult `ATTACK_DAMAGE`.
pub(crate) const BABY_ATTACK_DAMAGE: f64 = 0.5;
pub(crate) const ADULT_ATTACK_DAMAGE: f64 = 6.0;
/// Vanilla `ATTACK_INTERVAL` and `BABY_ATTACK_INTERVAL`.
pub(crate) const ATTACK_INTERVAL: i32 = 40;
pub(crate) const BABY_ATTACK_INTERVAL: i32 = 15;
/// Vanilla `setAttackTarget`: a target is fought for this long.
pub(crate) const ATTACK_DURATION: i64 = 200;
const BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.875, 0.0)];
/// Vanilla `BABY_DIMENSIONS`.
pub(crate) const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    0.75,
    0.85,
    0.625,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);
/// Vanilla `throwTarget`: up to ten whole radians either way (vanilla's `yRot` takes
/// radians, so the push really turns that far).
const THROW_ANGLE_SPREAD: i32 = 10;
const THROW_HORIZONTAL_MIN: f32 = 0.2;
const THROW_HORIZONTAL_SPREAD: f32 = 0.5;
const THROW_VERTICAL_SCALE: f64 = 0.5;

/// Vanilla `hurtAndThrowTarget`: an adult hits for half to one and a half times its
/// attack damage and tosses the target.
pub(crate) fn hurt_and_throw_target(
    world: &World,
    body: &dyn LivingEntity,
    entity: &SharedEntity,
    target: &SharedEntity,
) -> bool {
    let Some(living_target) = target.as_living_entity() else {
        return false;
    };
    let attack_damage = body
        .attributes()
        .lock()
        .get_value(vanilla_attributes::ATTACK_DAMAGE)
        .unwrap_or_default() as f32;
    let whole_damage = attack_damage as i32;
    let actual_damage = if !body.is_baby() && whole_damage > 0 {
        attack_damage / 2.0 + rand::random_range(0..whole_damage) as f32
    } else {
        attack_damage
    };
    let source = DamageSource::direct(
        &vanilla_damage_types::MOB_ATTACK,
        SharedEntity::clone(entity),
    );
    let was_hurt = living_target.hurt_server(world, &source, actual_damage);
    if was_hurt {
        let context = EnchantmentPostAttackContext::new(target, &source);
        enchantment_helper::do_post_attack_effects(world, target.as_ref(), &context);
        if !body.is_baby() {
            throw_target(body, living_target);
        }
    }
    was_hurt
}

/// Vanilla `throwTarget`: knocks the target away and up, less its knockback resistance.
pub(crate) fn throw_target(body: &dyn LivingEntity, target: &dyn LivingEntity) {
    let knockback = body
        .attributes()
        .lock()
        .get_value(vanilla_attributes::ATTACK_KNOCKBACK)
        .unwrap_or_default();
    let effective = knockback - target.knockback_resistance();
    if effective <= 0.0 {
        return;
    }
    let delta = target.position() - body.position();
    let angle = f64::from(rand::random_range(-THROW_ANGLE_SPREAD..=THROW_ANGLE_SPREAD));
    let horizontal_scale = effective
        * f64::from(rand::random::<f32>() * THROW_HORIZONTAL_SPREAD + THROW_HORIZONTAL_MIN);
    let horizontal = DVec3::new(delta.x, 0.0, delta.z).normalize_or_zero() * horizontal_scale;
    let (sin, cos) = angle.sin_cos();
    let pushed = DVec3::new(
        horizontal.x * cos + horizontal.z * sin,
        0.0,
        horizontal.z * cos - horizontal.x * sin,
    );
    let vertical = effective * f64::from(rand::random::<f32>()) * THROW_VERTICAL_SCALE;
    target.push_impulse(DVec3::new(pushed.x, vertical, pushed.z));
    target.mark_velocity_sync();
}
