//! Vanilla `GlowSquid`: a squid of dark underground water that dims when hurt.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::{borrow, owned};
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{
    entity_data::EntityPose,
    entity_type::{EntityDimensions, EntityTypeRef},
    particle_type::ParticleTypeRef,
    sound_event::SoundEventRef,
    sound_events, vanilla_blocks,
    vanilla_entity_data::GlowSquidEntityData,
    vanilla_particle_types,
};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{DowncastType, DowncastTypeKey, locks::SyncMutex, types::InteractionHand};

use super::{SQUID_AMBIENT_SOUND_INTERVAL, SQUID_GRAVITY, SQUID_SOUND_VOLUME, Squid, SquidBase};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableWaterCreature, Entity, EntityBase, EntityBaseLoad,
    EntityMovementEmission, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase,
    Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    water_creature_experience_reward,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const DARK_TICKS_REMAINING_TAG: &str = "DarkTicksRemaining";
/// Vanilla `GlowSquid.hurtServer`: a hurt glow squid stays dark this many ticks.
const DARK_TICKS_WHEN_HURT: i32 = 100;
/// Vanilla `checkGlowSquidSpawnRules`: glow squids spawn at least this far below sea level.
const SPAWN_DEPTH_BELOW_SEA_LEVEL: i32 = 33;

/// A glow squid.
#[entity_behavior(class = "GlowSquid", spawn_rule)]
pub struct GlowSquidEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    squid_base: SquidBase,
    entity_data: SyncMutex<GlowSquidEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `GlowSquidEntity`.
unsafe impl DowncastType for GlowSquidEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/glow_squid");
}

impl GlowSquidEntity {
    /// Vanilla `SpawnPlacements` predicate: `GlowSquid.checkGlowSquidSpawnRules`, pitch-dark
    /// water deep below sea level.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        pos.y() <= level.sea_level() - SPAWN_DEPTH_BELOW_SEA_LEVEL
            && level.raw_brightness(pos, 0) == 0
            && level.get_block_state(pos).get_block() == &vanilla_blocks::WATER
    };

    /// Creates a new glow squid.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved glow squid.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (living_base, mob_base) = SquidBase::new_living_and_mob_base(entity_type);
        let mut entity_data = GlowSquidEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            squid_base: SquidBase::new(),
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Ticks left until the glow squid lights up again after being hurt.
    #[must_use]
    pub fn dark_ticks_remaining(&self) -> i32 {
        *self.entity_data.lock().dark_ticks_remaining.get()
    }

    fn set_dark_ticks(&self, ticks: i32) {
        self.entity_data.lock().dark_ticks_remaining.set(ticks);
    }
}

impl Entity for GlowSquidEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn hurt(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let hurt = self.hurt_squid(world, source, amount);
        if hurt {
            self.set_dark_ticks(DARK_TICKS_WHEN_HURT);
        }
        hurt
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::Events
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        self.handle_ageable_water_creature_air_supply(air_supply);
    }

    fn get_default_gravity(&self) -> f64 {
        SQUID_GRAVITY
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.squid_dimensions()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn save_additional(&self, nbt: &mut owned::NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        nbt.insert(DARK_TICKS_REMAINING_TAG, self.dark_ticks_remaining());
    }

    fn load_additional(&self, nbt: borrow::NbtCompound<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.set_dark_ticks(nbt.int_value(DARK_TICKS_REMAINING_TAG).unwrap_or(0));
    }
}

impl LivingEntity for GlowSquidEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn sound_volume(&self) -> f32 {
        SQUID_SOUND_VOLUME
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn travel(&self, entity: &SharedEntity, _input: DVec3) -> Option<MoveResult> {
        self.squid_travel(entity)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = self.ai_step_squid(entity);
        let dark_ticks = self.dark_ticks_remaining();
        if dark_ticks > 0 {
            self.set_dark_ticks(dark_ticks - 1);
        }
        // VANILLA CLIENT-LOCAL: `Level.addParticle` spawns the glow particles.
        result
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GLOW_SQUID_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GLOW_SQUID_DEATH)
    }

    fn base_experience_reward(&self) -> i32 {
        water_creature_experience_reward()
    }
}

impl AgeableMob for GlowSquidEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }
}

impl Mob for GlowSquidEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    /// Vanilla `AgeableWaterCreature.checkSpawnObstruction`: water does not obstruct.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        AgeableMob::mob_interact_ageable(self, player, hand)
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GLOW_SQUID_AMBIENT)
    }

    fn ambient_sound_interval(&self) -> i32 {
        SQUID_AMBIENT_SOUND_INTERVAL
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for GlowSquidEntity {}

impl AgeableWaterCreature for GlowSquidEntity {}

impl Squid for GlowSquidEntity {
    fn squid_base(&self) -> &SquidBase {
        &self.squid_base
    }

    fn ink_particle(&self) -> ParticleTypeRef {
        &vanilla_particle_types::GLOW_SQUID_INK
    }

    fn squirt_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_GLOW_SQUID_SQUIRT
    }
}
