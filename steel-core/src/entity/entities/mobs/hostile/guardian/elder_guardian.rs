//! Vanilla `ElderGuardian`: the monument's persistent guardians, which tire the players
//! around them with mining fatigue.

use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::{CGameEvent, GameEventType};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ElderGuardianEntityData;
use steel_registry::{sound_events, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use super::glue::guardian_entity;
use super::{
    AMBIENT_SOUND_INTERVAL, Guardian, GuardianEntity, GuardianSounds, MAX_HEAD_X_ROT,
    WATER_WALK_TARGET_VALUE, XP_REWARD, is_water, new_guardian_mob_base,
};
use crate::entity::damage::DamageSource;
use crate::entity::mob_effect::add_effect_to_players_around;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob as _, MobBase,
    MobEffectInstance, Monster, PathfinderMob, SharedEntity, SpawnRule,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, World};

const ATTACK_DURATION: i32 = 60;
const STROLL_INTERVAL: i32 = 400;
/// Every this many ticks the elder tires the players within `EFFECT_RADIUS` blocks.
const EFFECT_INTERVAL: i32 = 1200;
const EFFECT_RADIUS: f64 = 50.0;
const EFFECT_DURATION: i32 = 6000;
const EFFECT_AMPLIFIER: i32 = 2;
/// Players whose fatigue ends within this many ticks get it again.
const EFFECT_DISPLAY_LIMIT: i32 = 1200;
/// The elder keeps within this many blocks of where it first settled.
const HOME_RADIUS: i32 = 16;
/// The curse game event's value: `1` plays the curse sound, `0` keeps it silent.
const CURSE_SOUND: f32 = 1.0;
const CURSE_SILENT: f32 = 0.0;

const ELDER_GUARDIAN_SOUNDS: GuardianSounds = GuardianSounds {
    ambient: &sound_events::ENTITY_ELDER_GUARDIAN_AMBIENT,
    ambient_land: &sound_events::ENTITY_ELDER_GUARDIAN_AMBIENT_LAND,
    hurt: &sound_events::ENTITY_ELDER_GUARDIAN_HURT,
    hurt_land: &sound_events::ENTITY_ELDER_GUARDIAN_HURT_LAND,
    death: &sound_events::ENTITY_ELDER_GUARDIAN_DEATH,
    death_land: &sound_events::ENTITY_ELDER_GUARDIAN_DEATH_LAND,
};

/// Vanilla `ElderGuardian`.
#[entity_behavior(class = "ElderGuardian", spawn_rule)]
pub struct ElderGuardianEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<ElderGuardianEntityData>,
    stroll_triggered: AtomicBool,
}

// SAFETY: The owner-scoped type key uniquely identifies ElderGuardianEntity.
unsafe impl DowncastType for ElderGuardianEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/elder_guardian");
}

impl ElderGuardianEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = GuardianEntity::SPAWN_RULE;

    /// Creates a new elder guardian.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved elder guardian.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mut entity_data = ElderGuardianEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let elder = Self {
            base,
            entity_type,
            living_base,
            mob_base: new_guardian_mob_base(STROLL_INTERVAL),
            entity_data: SyncMutex::new(entity_data),
            stroll_triggered: AtomicBool::new(false),
        };
        elder.set_xp_reward(XP_REWARD);
        elder.set_persistence_required();
        elder
    }

    /// The elder part of vanilla `ElderGuardian.customServerAiStep`: curses nearby
    /// players with mining fatigue now and then, and settles a home.
    fn tick_elder_curse(&self) {
        let Some(world) = self.level() else {
            return;
        };
        if self.tick_count().wrapping_add(self.id()) % EFFECT_INTERVAL == 0 {
            let fatigue = MobEffectInstance::with_duration(
                vanilla_mob_effects::MINING_FATIGUE,
                EFFECT_DURATION,
                EFFECT_AMPLIFIER,
            );
            let affected = add_effect_to_players_around(
                &world,
                Some(self),
                self.position(),
                EFFECT_RADIUS,
                &fatigue,
                EFFECT_DISPLAY_LIMIT,
            );
            let data = if self.is_silent() {
                CURSE_SILENT
            } else {
                CURSE_SOUND
            };
            for player in affected {
                player.send_packet(CGameEvent {
                    event: GameEventType::GuardianElderEffect,
                    data,
                });
            }
        }
        if !self.has_home() {
            self.set_home_to(self.block_position(), HOME_RADIUS);
        }
    }
}

guardian_entity! {
    ElderGuardianEntity;
    guardian {
        fn attack_duration(&self) -> i32 {
            ATTACK_DURATION
        }

        fn is_elder(&self) -> bool {
            true
        }

        fn sounds(&self) -> &'static GuardianSounds {
            &ELDER_GUARDIAN_SOUNDS
        }
    }
    mob {
        fn custom_server_ai_step(&self, _entity: &SharedEntity) {
            self.tick_elder_curse();
        }
    }
}
