use std::sync::Arc;

use glam::DVec3;
use steel_math::vector::normalize;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_attributes, vanilla_damage_types, vanilla_mob_effects};
use steel_utils::BlockPos;
use steel_utils::entity_events::EntityStatus;
use steel_utils::value_providers::UniformIntProvider;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::entities::GoatEntity;
use crate::entity::{Entity, LivingEntity, SharedEntity};

/// Vanilla `RamTarget.TIME_OUT_DURATION`, in ticks.
pub const TIME_OUT_DURATION: i32 = 200;
/// Vanilla `RamTarget.RAM_SPEED_FORCE_FACTOR`: the knockback grows with the body's speed.
pub const RAM_SPEED_FORCE_FACTOR: f32 = 1.65;
/// The speed part of the knockback stays within these bounds.
const MIN_SPEED_FACTOR: f32 = 0.2;
const MAX_SPEED_FACTOR: f32 = 3.0;
/// Each level of speed adds, and each of slowness removes, this much knockback.
const SPEED_EFFECT_POWER_PER_LEVEL: f32 = 0.25;
/// A blocked ram knocks back half as hard.
const BLOCKED_KNOCKBACK_FACTOR: f32 = 0.5;
/// The ram ends once its walk target is this close to its ram target, in blocks.
const REACHED_TARGET_DISTANCE: f64 = 0.25;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Charges at the ram target, hurting and knocking back the first mob it runs into or
/// snapping a horn on a hard block (vanilla `RamTarget`, which only goats use).
pub struct RamTarget {
    get_time_between_rams: fn(&GoatEntity) -> UniformIntProvider,
    ram_targeting: TargetingConditions,
    speed: f32,
    get_knockback_force: fn(&GoatEntity) -> f64,
    ram_direction: DVec3,
    get_impact_sound: fn(&GoatEntity) -> SoundEventRef,
    get_horn_break_sound: fn(&GoatEntity) -> SoundEventRef,
}

impl RamTarget {
    /// Charges at `speed`, hitting targets passing `ram_targeting`, then waits
    /// `get_time_between_rams` before preparing the next ram.
    #[must_use]
    pub(crate) fn new(
        get_time_between_rams: fn(&GoatEntity) -> UniformIntProvider,
        ram_targeting: TargetingConditions,
        speed: f32,
        get_knockback_force: fn(&GoatEntity) -> f64,
        get_impact_sound: fn(&GoatEntity) -> SoundEventRef,
        get_horn_break_sound: fn(&GoatEntity) -> SoundEventRef,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::RAM_COOLDOWN_TICKS.key(), MemoryStatus::ValueAbsent),
                (memory::RAM_TARGET.key(), MemoryStatus::ValuePresent),
            ],
            TIME_OUT_DURATION,
            Self {
                get_time_between_rams,
                ram_targeting,
                speed,
                get_knockback_force,
                ram_direction: DVec3::ZERO,
                get_impact_sound,
                get_horn_break_sound,
            },
        )
    }

    /// Hurts and knocks back `ram_target`, softened if it blocks.
    fn ram(&self, ctx: &BehaviorContext<'_, GoatEntity>, target: &SharedEntity) {
        let Some(ram_target) = target.as_living_entity() else {
            return;
        };
        let body = ctx.body;
        let world = ctx.world;
        let damage_source = DamageSource::direct(
            &vanilla_damage_types::MOB_ATTACK_NO_AGGRO,
            Arc::clone(ctx.entity),
        );
        let damage = body
            .attributes()
            .lock()
            .required_value(vanilla_attributes::ATTACK_DAMAGE) as f32;
        if ram_target.hurt_server(world, &damage_source, damage) {
            let context = EnchantmentPostAttackContext::new(target, &damage_source);
            enchantment_helper::do_post_attack_effects(world, target.as_ref(), &context);
        }

        let effect_level = |effect| {
            body.mob_effect(effect)
                .map_or(0, |effect| effect.amplifier() + 1)
        };
        let speed_boost_power = SPEED_EFFECT_POWER_PER_LEVEL
            * (effect_level(vanilla_mob_effects::SPEED)
                - effect_level(vanilla_mob_effects::SLOWNESS)) as f32;
        let speed_factor = (body.get_speed() * RAM_SPEED_FORCE_FACTOR)
            .clamp(MIN_SPEED_FACTOR, MAX_SPEED_FACTOR)
            + speed_boost_power;
        let source =
            DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(ctx.entity));
        let blocked_damage = ram_target.apply_item_blocking(world, &source, damage);
        let blocking_factor = if blocked_damage > 0.0 {
            BLOCKED_KNOCKBACK_FACTOR
        } else {
            1.0
        };
        ram_target.knockback_from(
            f64::from(blocking_factor * speed_factor) * (self.get_knockback_force)(body),
            self.ram_direction.x,
            self.ram_direction.z,
            &source,
            damage,
            false,
        );
    }

    /// Vanilla `hasRammedHornBreakingBlock`: whether the block ahead, at its feet or head
    /// height, snaps goat horns.
    fn has_rammed_horn_breaking_block(ctx: &BehaviorContext<'_, GoatEntity>) -> bool {
        let body = ctx.body;
        let velocity = body.velocity();
        let horizontal_movement_normalized = normalize(DVec3::new(velocity.x, 0.0, velocity.z));
        let ahead = body.position() + horizontal_movement_normalized;
        let facing_block_position = BlockPos::containing(ahead.x, ahead.y, ahead.z);
        let snaps = |pos: BlockPos| {
            ctx.world
                .get_block_state(pos)
                .get_block()
                .has_tag(&BlockTag::SNAPS_GOAT_HORN)
        };
        snaps(facing_block_position) || snaps(facing_block_position.above())
    }

    fn play_sound(ctx: &BehaviorContext<'_, GoatEntity>, sound: SoundEventRef) {
        ctx.world.play_sound_at(
            sound,
            SoundSource::Neutral,
            ctx.body.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
    }

    fn finish_ram(&self, ctx: &BehaviorContext<'_, GoatEntity>) {
        ctx.body.broadcast_entity_event(EntityStatus::EndRam);
        let brain = ctx.brain();
        brain.set_memory(
            &memory::RAM_COOLDOWN_TICKS,
            BehaviorUtils::sample((self.get_time_between_rams)(ctx.body)),
        );
        brain.erase_memory(&memory::RAM_TARGET);
    }
}

impl BehaviorHooks<GoatEntity> for RamTarget {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, GoatEntity>) -> bool {
        ctx.brain().has_memory_value(&memory::RAM_TARGET)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, GoatEntity>) -> bool {
        ctx.brain().has_memory_value(&memory::RAM_TARGET)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, GoatEntity>) {
        let brain = ctx.brain();
        let Some(ram_target_pos) = brain.get_memory(&memory::RAM_TARGET) else {
            return;
        };
        let cur_pos = ctx.body.block_position();
        self.ram_direction = normalize(DVec3::new(
            f64::from(cur_pos.x()) - ram_target_pos.x,
            0.0,
            f64::from(cur_pos.z()) - ram_target_pos.z,
        ));
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_position(ram_target_pos, self.speed, WALK_TARGET_CLOSE_ENOUGH_DIST),
        );
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, GoatEntity>) {
        let body = ctx.body;
        let nearby_entity = ctx
            .world
            .get_entities_of_class_matching(&body.bounding_box(), |entity| {
                entity
                    .as_living_entity()
                    .is_some_and(|living| self.ram_targeting.test(ctx.world, Some(body), living))
            })
            .into_iter()
            .next();
        if let Some(target) = nearby_entity {
            self.ram(ctx, &target);
            self.finish_ram(ctx);
            Self::play_sound(ctx, (self.get_impact_sound)(body));
        } else if Self::has_rammed_horn_breaking_block(ctx) {
            Self::play_sound(ctx, (self.get_impact_sound)(body));
            if body.drop_horn() {
                Self::play_sound(ctx, (self.get_horn_break_sound)(body));
            }
            self.finish_ram(ctx);
        } else {
            let brain = ctx.brain();
            let lost_or_reached_target = match (
                brain.get_memory(&memory::WALK_TARGET),
                brain.get_memory(&memory::RAM_TARGET),
            ) {
                (Some(walk_target), Some(ram_target)) => {
                    walk_target
                        .target()
                        .current_position()
                        .distance_squared(ram_target)
                        < REACHED_TARGET_DISTANCE * REACHED_TARGET_DISTANCE
                }
                _ => true,
            };
            if lost_or_reached_target {
                self.finish_ram(ctx);
            }
        }
    }
}
