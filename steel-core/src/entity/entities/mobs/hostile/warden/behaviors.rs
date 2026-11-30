//! Vanilla `ai/behavior/warden`: the warden's own brain behaviors.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityAttachment;
use steel_registry::particle_type::ParticleData;
use steel_registry::{sound_events, vanilla_damage_types, vanilla_particle_types};
use steel_utils::entity_events::EntityStatus;
use steel_utils::value_providers::UniformIntProvider;

use super::{SONIC_BOOM_DISTANCE_XZ, SONIC_BOOM_DISTANCE_Y, WardenEntity, ai};
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorHooks, BehaviorUtils,
    BlockPosTracker, absent, present, registered,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::damage::DamageSource;
use crate::entity::{Entity as _, EntityPose, LivingEntity as _, Mob as _, RemovalReason};
#[cfg(test)]
use crate::{entity::SharedEntity, world::World};

const DIG_VOLUME: f32 = 5.0;
const SOUND_PITCH: f32 = 1.0;
const ROAR_VOLUME: f32 = 3.0;
const SONIC_VOLUME: f32 = 3.0;
/// Vanilla `Roar.TICKS_BEFORE_PLAYING_ROAR_SOUND`.
const TICKS_BEFORE_PLAYING_ROAR_SOUND: i64 = 25;
/// Vanilla `Roar.ROAR_ANGER_INCREASE`.
const ROAR_ANGER_INCREASE: i32 = 20;
/// Vanilla `Sniffing.ANGER_FROM_SNIFFING_MAX_DISTANCE_XZ` and `_Y`.
const ANGER_FROM_SNIFFING_MAX_DISTANCE_XZ: f64 = 6.0;
const ANGER_FROM_SNIFFING_MAX_DISTANCE_Y: f64 = 20.0;
/// Vanilla `TryToSniff.SNIFF_COOLDOWN`.
const SNIFF_COOLDOWN: UniformIntProvider = UniformIntProvider {
    min_inclusive: 100,
    max_inclusive: 200,
};
/// Vanilla `SonicBoom.DURATION`: `ceil(60)` ticks.
const SONIC_BOOM_DURATION: i32 = 60;
/// Vanilla `SonicBoom.TICKS_BEFORE_PLAYING_SOUND`: `ceil(34)` ticks.
const SONIC_BOOM_TICKS_BEFORE_SOUND: i32 = 34;
/// Vanilla `SonicBoom.COOLDOWN`.
const SONIC_BOOM_COOLDOWN: i32 = 40;
const SONIC_BOOM_DAMAGE: f32 = 10.0;
const SONIC_BOOM_KNOCKBACK_VERTICAL: f64 = 0.5;
const SONIC_BOOM_KNOCKBACK_HORIZONTAL: f64 = 2.5;
/// Vanilla `floor(length) + 7`: the particle trail runs past the target.
const SONIC_BOOM_EXTRA_PARTICLE_STEPS: i32 = 7;

/// Vanilla `Emerging`: rises out of the ground.
pub(super) struct Emerging;

impl Emerging {
    pub(super) fn create(ticks: i32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::IS_EMERGING.key(), MemoryStatus::ValuePresent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
            ],
            ticks,
            Self,
        )
    }
}

impl BehaviorHooks<WardenEntity> for Emerging {
    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        ctx.body.set_pose(EntityPose::Emerging);
        ctx.body
            .play_sound(&sound_events::ENTITY_WARDEN_EMERGE, DIG_VOLUME, SOUND_PITCH);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        if ctx.body.pose() == EntityPose::Emerging {
            ctx.body.set_pose(EntityPose::Standing);
        }
    }
}

/// Vanilla `Digging`: sinks into the ground and leaves for good.
pub(super) struct Digging;

impl Digging {
    pub(super) fn create(ticks: i32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            ticks,
            Self,
        )
    }
}

impl BehaviorHooks<WardenEntity> for Digging {
    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        ctx.body.removal_reason().is_none()
    }

    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        ctx.body.on_ground() || ctx.body.is_in_liquid()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        if ctx.body.on_ground() {
            ctx.body.set_pose(EntityPose::Digging);
            ctx.body
                .play_sound(&sound_events::ENTITY_WARDEN_DIG, DIG_VOLUME, SOUND_PITCH);
        } else {
            ctx.body.play_sound(
                &sound_events::ENTITY_WARDEN_AGITATED,
                DIG_VOLUME,
                SOUND_PITCH,
            );
            self.stop(ctx);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        if ctx.body.removal_reason().is_none() {
            ctx.body.set_removed(RemovalReason::Discarded);
        }
    }
}

/// Vanilla `Roar`: roars at its target, then fights it.
pub(super) struct Roar;

impl Roar {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::ROAR_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::ROAR_SOUND_COOLDOWN.key(), MemoryStatus::Registered),
                (memory::ROAR_SOUND_DELAY.key(), MemoryStatus::Registered),
            ],
            ai::ROAR_DURATION,
            Self,
        )
    }
}

impl BehaviorHooks<WardenEntity> for Roar {
    fn start(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        let brain = ctx.brain();
        brain.set_memory_with_expiry(
            &memory::ROAR_SOUND_DELAY,
            (),
            TICKS_BEFORE_PLAYING_ROAR_SOUND,
        );
        brain.erase_memory(&memory::WALK_TARGET);
        let Some(target) = brain.get_memory(&memory::ROAR_TARGET) else {
            return;
        };
        BehaviorUtils::look_at_entity(ctx.body, target.entity());
        ctx.body.set_pose(EntityPose::Roaring);
        ctx.body
            .increase_anger_at(Some(target.entity()), ROAR_ANGER_INCREASE, false);
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        true
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        let brain = ctx.brain();
        if !brain.has_memory_value(&memory::ROAR_SOUND_DELAY)
            && !brain.has_memory_value(&memory::ROAR_SOUND_COOLDOWN)
        {
            brain.set_memory_with_expiry(
                &memory::ROAR_SOUND_COOLDOWN,
                (),
                i64::from(ai::ROAR_DURATION) - TICKS_BEFORE_PLAYING_ROAR_SOUND,
            );
            ctx.body
                .play_sound(&sound_events::ENTITY_WARDEN_ROAR, ROAR_VOLUME, SOUND_PITCH);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        if ctx.body.pose() == EntityPose::Roaring {
            ctx.body.set_pose(EntityPose::Standing);
        }
        let brain = ctx.brain();
        if let Some(target) = brain.get_memory(&memory::ROAR_TARGET) {
            ctx.body.set_attack_target(target.entity());
        }
        brain.erase_memory(&memory::ROAR_TARGET);
    }
}

/// Vanilla `SetRoarTarget`: roars at the suspect it is angry at.
pub(super) struct SetRoarTarget;

impl SetRoarTarget {
    pub(super) fn create() -> impl BehaviorControl<WardenEntity> {
        BehaviorBuilder::create(
            (
                absent(&memory::ROAR_TARGET),
                absent(&memory::ATTACK_TARGET),
                registered(&memory::CANT_REACH_WALK_TARGET_SINCE),
            ),
            |ctx: &BehaviorContext<'_, WardenEntity>, (roar_target, _, cant_reach_since)| {
                let Some(target) = ctx
                    .body
                    .entity_angry_at()
                    .filter(|target| ctx.body.can_target_entity(target.as_ref()))
                    .and_then(LivingEntityHandle::new)
                else {
                    return false;
                };
                let brain = ctx.brain();
                roar_target.set(brain, target);
                cant_reach_since.erase(brain);
                true
            },
        )
    }
}

/// Vanilla `SetWardenLookTarget`: looks at the roar target, or else the disturbance.
pub(super) struct SetWardenLookTarget;

impl SetWardenLookTarget {
    pub(super) fn create() -> impl BehaviorControl<WardenEntity> {
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                registered(&memory::DISTURBANCE_LOCATION),
                registered(&memory::ROAR_TARGET),
                absent(&memory::ATTACK_TARGET),
            ),
            |ctx: &BehaviorContext<'_, WardenEntity>,
             (look_target, disturbance, roar_target, _)| {
                let Some(target) = roar_target
                    .try_get()
                    .map(|target| target.entity().block_position())
                    .or_else(|| disturbance.try_get().copied())
                else {
                    return false;
                };
                look_target.set(ctx.brain(), BlockPosTracker::new(target).into());
                true
            },
        )
    }
}

/// Vanilla `Sniffing`: sniffs, then angers at whatever it smelled close by.
pub(super) struct Sniffing;

impl Sniffing {
    pub(super) fn create(ticks: i32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::IS_SNIFFING.key(), MemoryStatus::ValuePresent),
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::NEAREST_ATTACKABLE.key(), MemoryStatus::Registered),
                (memory::DISTURBANCE_LOCATION.key(), MemoryStatus::Registered),
                (memory::SNIFF_COOLDOWN.key(), MemoryStatus::Registered),
            ],
            ticks,
            Self,
        )
    }
}

impl BehaviorHooks<WardenEntity> for Sniffing {
    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        ctx.body
            .play_sound(&sound_events::ENTITY_WARDEN_SNIFF, DIG_VOLUME, SOUND_PITCH);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        let body = ctx.body;
        if body.pose() == EntityPose::Sniffing {
            body.set_pose(EntityPose::Standing);
        }
        let brain = ctx.brain();
        brain.erase_memory(&memory::IS_SNIFFING);
        let Some(smelled) = brain
            .get_memory(&memory::NEAREST_ATTACKABLE)
            .filter(|entity| body.can_target_entity(entity.entity().as_ref()))
        else {
            return;
        };
        if body.closer_than_xz_y(
            smelled.entity().as_ref(),
            ANGER_FROM_SNIFFING_MAX_DISTANCE_XZ,
            ANGER_FROM_SNIFFING_MAX_DISTANCE_Y,
        ) {
            body.increase_anger_at_default(Some(smelled.entity()));
        }
        if !brain.has_memory_value(&memory::DISTURBANCE_LOCATION) {
            ai::WardenAi::set_disturbance_location(
                body,
                ctx.world,
                smelled.entity().block_position(),
            );
        }
    }
}

/// Vanilla `TryToSniff`: stops to sniff when something targetable is near.
pub(super) struct TryToSniff;

impl TryToSniff {
    pub(super) fn create() -> impl BehaviorControl<WardenEntity> {
        BehaviorBuilder::create(
            (
                registered(&memory::IS_SNIFFING),
                registered(&memory::WALK_TARGET),
                absent(&memory::SNIFF_COOLDOWN),
                present(&memory::NEAREST_ATTACKABLE),
                absent(&memory::DISTURBANCE_LOCATION),
            ),
            |ctx: &BehaviorContext<'_, WardenEntity>, (sniffing, walk_target, cooldown, _, _)| {
                let brain = ctx.brain();
                sniffing.set(brain, ());
                cooldown.set_with_expiry(
                    brain,
                    (),
                    i64::from(BehaviorUtils::sample(SNIFF_COOLDOWN)),
                );
                walk_target.erase(brain);
                ctx.body.set_pose(EntityPose::Sniffing);
                true
            },
        )
    }
}

/// Vanilla `SonicBoom`: charges, then blasts its target through walls and armor.
pub(super) struct SonicBoom;

impl SonicBoom {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::SONIC_BOOM_COOLDOWN.key(), MemoryStatus::ValueAbsent),
                (
                    memory::SONIC_BOOM_SOUND_COOLDOWN.key(),
                    MemoryStatus::Registered,
                ),
                (
                    memory::SONIC_BOOM_SOUND_DELAY.key(),
                    MemoryStatus::Registered,
                ),
            ],
            SONIC_BOOM_DURATION,
            Self,
        )
    }

    /// Vanilla `setCooldown`.
    pub(super) fn set_cooldown(warden: &WardenEntity, cooldown: i32) {
        warden.living_base().brain().set_memory_with_expiry(
            &memory::SONIC_BOOM_COOLDOWN,
            (),
            i64::from(cooldown),
        );
    }

    fn in_range(warden: &WardenEntity, target: &LivingEntityHandle) -> bool {
        warden.closer_than_xz_y(
            target.entity().as_ref(),
            SONIC_BOOM_DISTANCE_XZ,
            SONIC_BOOM_DISTANCE_Y,
        )
    }

    /// Vanilla's blast: a particle trail to the target, then damage and knockback.
    fn blast(ctx: &BehaviorContext<'_, WardenEntity>, target: &LivingEntityHandle) {
        let body = ctx.body;
        let Some(living) = target.living() else {
            return;
        };
        let dimensions = body.base().dimensions();
        let source = body.position()
            + dimensions.attachments.get_clamped(
                EntityAttachment::WardenChest,
                0,
                body.rotation().0,
                dimensions,
            );
        let delta = living.position() + DVec3::new(0.0, living.get_eye_height(), 0.0) - source;
        let direction = delta.normalize_or_zero();
        let steps = delta.length().floor() as i32 + SONIC_BOOM_EXTRA_PARTICLE_STEPS;
        for step in 1..steps {
            ctx.world.send_particles(
                ParticleData::simple(&vanilla_particle_types::SONIC_BOOM),
                source + direction * f64::from(step),
                1,
                DVec3::ZERO,
                0.0,
            );
        }
        body.play_sound(
            &sound_events::ENTITY_WARDEN_SONIC_BOOM,
            SONIC_VOLUME,
            SOUND_PITCH,
        );
        let damage =
            DamageSource::direct(&vanilla_damage_types::SONIC_BOOM, Arc::clone(ctx.entity));
        if living.hurt_server(ctx.world, &damage, SONIC_BOOM_DAMAGE) {
            let resistance = 1.0 - living.knockback_resistance();
            target.entity().push_impulse(DVec3::new(
                direction.x * SONIC_BOOM_KNOCKBACK_HORIZONTAL * resistance,
                direction.y * SONIC_BOOM_KNOCKBACK_VERTICAL * resistance,
                direction.z * SONIC_BOOM_KNOCKBACK_HORIZONTAL * resistance,
            ));
        }
    }
}

#[cfg(test)]
impl SonicBoom {
    /// Fires the blast at `target` right away.
    pub(super) fn blast_for_test(
        world: &Arc<World>,
        warden: &WardenEntity,
        entity: &SharedEntity,
        target: &LivingEntityHandle,
    ) {
        let ctx = BehaviorContext {
            world,
            body: warden,
            entity,
            game_time: 0,
        };
        Self::blast(&ctx, target);
    }
}

impl BehaviorHooks<WardenEntity> for SonicBoom {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        ctx.brain()
            .get_memory(&memory::ATTACK_TARGET)
            .is_some_and(|target| Self::in_range(ctx.body, &target))
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, WardenEntity>) -> bool {
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        let brain = ctx.brain();
        brain.set_memory_with_expiry(
            &memory::ATTACK_COOLING_DOWN,
            true,
            i64::from(SONIC_BOOM_DURATION),
        );
        brain.set_memory_with_expiry(
            &memory::SONIC_BOOM_SOUND_DELAY,
            (),
            i64::from(SONIC_BOOM_TICKS_BEFORE_SOUND),
        );
        ctx.body.broadcast_entity_event(EntityStatus::SonicCharge);
        ctx.body.play_sound(
            &sound_events::ENTITY_WARDEN_SONIC_CHARGE,
            SONIC_VOLUME,
            SOUND_PITCH,
        );
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        let brain = ctx.brain();
        let target = brain.get_memory(&memory::ATTACK_TARGET);
        if let Some(target) = &target {
            let head_rot_speed = ctx.body.head_rot_speed();
            let max_head_x_rot = ctx.body.max_head_x_rot();
            ctx.body
                .mob_base()
                .controls()
                .lock()
                .look_control
                .set_look_at(target.entity().position(), head_rot_speed, max_head_x_rot);
        }
        if brain.has_memory_value(&memory::SONIC_BOOM_SOUND_DELAY)
            || brain.has_memory_value(&memory::SONIC_BOOM_SOUND_COOLDOWN)
        {
            return;
        }
        brain.set_memory_with_expiry(
            &memory::SONIC_BOOM_SOUND_COOLDOWN,
            (),
            i64::from(SONIC_BOOM_DURATION - SONIC_BOOM_TICKS_BEFORE_SOUND),
        );
        if let Some(target) = target
            && ctx.body.can_target_entity(target.entity().as_ref())
            && Self::in_range(ctx.body, &target)
        {
            Self::blast(ctx, &target);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, WardenEntity>) {
        Self::set_cooldown(ctx.body, SONIC_BOOM_COOLDOWN);
    }
}
