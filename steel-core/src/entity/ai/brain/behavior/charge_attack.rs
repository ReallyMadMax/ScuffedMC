use std::sync::Arc;

use glam::DVec3;
use steel_math::vector::normalize;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{vanilla_attributes, vanilla_damage_types, vanilla_mob_effects};

use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::{Animal, Entity, SharedEntity, TamableAnimal};

/// Each level of speed adds, and each of slowness removes, this much knockback.
const SPEED_EFFECT_POWER_PER_LEVEL: f32 = 0.25;
/// The speed part of the knockback stays within these bounds.
const MIN_SPEED_FACTOR: f32 = 0.2;
const MAX_SPEED_FACTOR: f32 = 2.0;
/// The body turns fully towards its target every tick.
const LOOK_AT_MAX_TURN: f32 = 360.0;
/// The charge sound plays at `Entity.playSound`'s defaults.
const CHARGE_SOUND_VOLUME: f32 = 1.0;
const CHARGE_SOUND_PITCH: f32 = 1.0;

/// Dashes straight at the attack target, hitting and knocking back the first entity it
/// runs into (vanilla `ChargeAttack`).
pub struct ChargeAttack {
    time_between_attacks: i32,
    charge_targeting: TargetingConditions,
    speed: f32,
    knockback_force: f32,
    max_charge_distance: f64,
    max_target_detection_distance: f64,
    charge_sound: SoundEventRef,
    charge_velocity_vector: DVec3,
    start_position: DVec3,
}

impl ChargeAttack {
    /// Charges at `speed` blocks per tick for at most `max_charge_distance` blocks while
    /// the target stays within `max_target_detection_distance`, hitting entities passing
    /// `charge_targeting` and then waiting `time_between_attacks` ticks.
    #[must_use]
    pub fn new(
        time_between_attacks: i32,
        charge_targeting: TargetingConditions,
        speed: f32,
        knockback_force: f32,
        max_charge_distance: f64,
        max_target_detection_distance: f64,
        charge_sound: SoundEventRef,
    ) -> Behavior<Self> {
        Behavior::new(
            vec![
                (
                    memory::CHARGE_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
            ],
            Self {
                time_between_attacks,
                charge_targeting,
                speed,
                knockback_force,
                max_charge_distance,
                max_target_detection_distance,
                charge_sound,
                charge_velocity_vector: DVec3::ZERO,
                start_position: DVec3::ZERO,
            },
        )
    }

    fn deal_damage_to_target<E: Animal>(
        ctx: &BehaviorContext<'_, E>,
        target: &SharedEntity,
        damage_source: &DamageSource,
        damage: f32,
    ) {
        let Some(living) = target.as_living_entity() else {
            return;
        };
        if living.hurt_server(ctx.world, damage_source, damage) {
            let context = EnchantmentPostAttackContext::new(target, damage_source);
            enchantment_helper::do_post_attack_effects(ctx.world, target.as_ref(), &context);
        }
    }

    fn deal_knock_back<E: Animal>(
        &self,
        body: &E,
        target: &dyn Entity,
        damage_source: &DamageSource,
        damage: f32,
    ) {
        let effect_level = |effect| {
            body.mob_effect(effect)
                .map_or(0, |effect| effect.amplifier() + 1)
        };
        let speed_boost_power = SPEED_EFFECT_POWER_PER_LEVEL
            * (effect_level(vanilla_mob_effects::SPEED)
                - effect_level(vanilla_mob_effects::SLOWNESS)) as f32;
        let movement_speed = body
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
        let speed_factor = (self.speed * movement_speed).clamp(MIN_SPEED_FACTOR, MAX_SPEED_FACTOR)
            + speed_boost_power;
        body.cause_extra_knockback(
            target,
            f64::from(speed_factor * self.knockback_force),
            body.velocity(),
            damage_source,
            damage,
            false,
        );
    }
}

impl<E: Animal> BehaviorHooks<E> for ChargeAttack {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain().has_memory_value(&memory::ATTACK_TARGET)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let brain = ctx.brain();
        let Some(attack_target) = brain.get_memory(&memory::ATTACK_TARGET) else {
            return false;
        };
        let body = ctx.body;
        if body.as_tamable_animal().is_some_and(TamableAnimal::is_tame) {
            return false;
        }
        let position = body.position();
        if position.distance_squared(self.start_position)
            >= self.max_charge_distance * self.max_charge_distance
        {
            return false;
        }
        let target = attack_target.entity();
        if target.position().distance_squared(position)
            >= self.max_target_detection_distance * self.max_target_detection_distance
        {
            return false;
        }
        body.has_line_of_sight(target.as_ref())
            && !brain.has_memory_value(&memory::CHARGE_COOLDOWN_TICKS)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        self.start_position = body.position();
        let Some(attack_target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        let direction = normalize(attack_target.entity().position() - body.position());
        self.charge_velocity_vector = direction * f64::from(self.speed);
        if self.can_still_use(ctx) {
            body.play_sound(self.charge_sound, CHARGE_SOUND_VOLUME, CHARGE_SOUND_PITCH);
        }
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let Some(attack_target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        body.look_at_turning(
            attack_target.entity().as_ref(),
            LOOK_AT_MAX_TURN,
            LOOK_AT_MAX_TURN,
        );
        body.set_velocity(self.charge_velocity_vector);
        let colliding = ctx
            .world
            .get_entities_of_class_matching(&body.bounding_box(), |entity| {
                entity
                    .as_living_entity()
                    .is_some_and(|living| self.charge_targeting.test(ctx.world, Some(body), living))
            })
            .into_iter()
            .next();
        let Some(target) = colliding else {
            return;
        };
        if body.has_passenger(target.as_ref()) {
            return;
        }

        let damage_source =
            DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(ctx.entity));
        let damage = body
            .attributes()
            .lock()
            .required_value(vanilla_attributes::ATTACK_DAMAGE) as f32;
        Self::deal_damage_to_target(ctx, &target, &damage_source, damage);
        self.deal_knock_back(body, target.as_ref(), &damage_source, damage);
        <Self as BehaviorHooks<E>>::stop(self, ctx);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        brain.set_memory(&memory::CHARGE_COOLDOWN_TICKS, self.time_between_attacks);
        brain.erase_memory(&memory::ATTACK_TARGET);
    }
}
