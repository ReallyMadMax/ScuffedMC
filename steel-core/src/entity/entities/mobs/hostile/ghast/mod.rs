//! Vanilla `Ghast`: a floating Nether mob that shoots exploding fireballs.

mod goals;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::GhastEntityData;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

pub(crate) use goals::GhastLookGoal;
use goals::GhastShootFireballGoal;

use crate::enchantment_helper;
use crate::entity::ai::control::GhastMoveControl;
use crate::entity::ai::goal::{NearestAttackableTargetGoal, RandomFloatAroundGoal};
use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Enemy, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
/// Vanilla `DEFAULT_EXPLOSION_POWER`.
const DEFAULT_EXPLOSION_POWER: i32 = 1;
const EXPLOSION_POWER_TAG: &str = "ExplosionPower";
/// Vanilla `travel`: `travelFlying(input, 0.02F)`.
const FLYING_SPEED: f32 = 0.02;
/// Vanilla `getSoundVolume`.
const SOUND_VOLUME: f32 = 5.0;
/// Vanilla `checkGhastSpawnRules`: one try in twenty.
const SPAWN_CHANCE: i32 = 20;
/// Vanilla `getMaxSpawnClusterSize`.
const MAX_SPAWN_CLUSTER_SIZE: i32 = 1;
/// Vanilla `hurtServer`: a fireball a player sends back is fatal.
const REFLECTED_FIREBALL_DAMAGE: f32 = 1000.0;
/// Vanilla `registerGoals` target filter: players within four blocks of its height.
const TARGET_MAX_HEIGHT_DIFFERENCE: f64 = 4.0;
const TARGET_INTERVAL: i32 = 10;
const RANDOM_FLOAT_PRIORITY: i32 = 5;
const LOOK_PRIORITY: i32 = 7;
const SHOOT_PRIORITY: i32 = 7;
/// Vanilla `GhastMoveControl(this, false, () -> false)`.
const MOVES_CAREFULLY: bool = false;
/// Vanilla `leashElasticDistance` and `leashSnapDistance`.
const LEASH_ELASTIC_DISTANCE: f64 = 10.0;
const LEASH_SNAP_DISTANCE: f64 = 16.0;

/// A ghast.
#[entity_behavior(class = "Ghast", spawn_rule)]
pub struct GhastEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<GhastEntityData>,
    explosion_power: SyncMutex<i32>,
    move_control: SyncMutex<GhastMoveControl>,
}

// SAFETY: The owner-scoped type key uniquely identifies GhastEntity.
unsafe impl DowncastType for GhastEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ghast");
}

impl GhastEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_ghast_spawn_rules;

    /// Creates a new ghast.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved ghast.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = GhastEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(RANDOM_FLOAT_PRIORITY, RandomFloatAroundGoal::new(0));
            goals.add_goal(LOOK_PRIORITY, GhastLookGoal);
            goals.add_goal(SHOOT_PRIORITY, GhastShootFireballGoal::new());
        }
        mob_base.target_selector().lock().add_goal(
            1,
            NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                TARGET_INTERVAL,
                true,
                false,
                |target, _world, ghast| {
                    ghast.is_some_and(|ghast| {
                        (target.position().y - ghast.position().y).abs()
                            <= TARGET_MAX_HEIGHT_DIFFERENCE
                    })
                },
            ),
        );
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            explosion_power: SyncMutex::new(DEFAULT_EXPLOSION_POWER),
            move_control: SyncMutex::new(GhastMoveControl::new(MOVES_CAREFULLY)),
        }
    }

    /// Vanilla `checkGhastSpawnRules`.
    fn check_ghast_spawn_rules(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        level.get_level().difficulty() != Difficulty::Peaceful
            && random.next_i32_bounded(SPAWN_CHANCE) == 0
            && <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    }

    /// Vanilla `isCharging`.
    #[must_use]
    pub fn is_charging(&self) -> bool {
        *self.entity_data.lock().is_charging.get()
    }

    /// Vanilla `setCharging`.
    pub fn set_charging(&self, charging: bool) {
        self.entity_data.lock().is_charging.set(charging);
    }

    /// Vanilla `getExplosionPower`.
    #[must_use]
    pub fn explosion_power(&self) -> i32 {
        *self.explosion_power.lock()
    }

    /// Vanilla `isReflectedFireball`: its own fireball, punched back by a player.
    fn is_reflected_fireball(source: &DamageSource) -> bool {
        source
            .direct_entity()
            .is_some_and(|direct| direct.entity_type() == &vanilla_entities::FIREBALL)
            && source
                .causing_entity()
                .is_some_and(|cause| cause.entity_type() == &vanilla_entities::PLAYER)
    }
}

impl Enemy for GhastEntity {}

impl DefaultEntityPush for GhastEntity {}

impl Entity for GhastEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.entity_type
            .dimensions
            .scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Hostile
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    /// Vanilla `checkFallDamage` does nothing: ghasts float.
    fn check_fall_damage(
        self: Arc<Self>,
        _vertical_movement: f64,
        _on_ground: bool,
        _on_state: BlockStateId,
        _pos: BlockPos,
        _world: &Arc<World>,
    ) {
    }

    fn on_climbable(&self) -> bool {
        false
    }

    fn support_quad_leash_as_holder(&self) -> bool {
        true
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert(
            EXPLOSION_POWER_TAG,
            NbtTag::Byte(self.explosion_power() as i8),
        );
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        *self.explosion_power.lock() = nbt
            .byte_value(EXPLOSION_POWER_TAG)
            .map_or(DEFAULT_EXPLOSION_POWER, i32::from);
    }
}

impl LivingEntity for GhastEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    /// Vanilla `isInvulnerableTo`: a reflected fireball always gets through.
    fn is_invulnerable_to(&self, _world: &World, source: &DamageSource) -> bool {
        (self.is_invulnerable() && !source.bypasses_invulnerability())
            || (!Self::is_reflected_fireball(source)
                && (self.default_is_invulnerable_to(source)
                    || enchantment_helper::is_immune_to_damage(self, source)))
    }

    /// Vanilla `hurtServer`: a reflected fireball deals a thousand.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if Self::is_reflected_fireball(source) {
            let _ = self.default_hurt_server(world, source, REFLECTED_FIREBALL_DAMAGE);
            return true;
        }
        !self.is_invulnerable_to(world, source) && self.default_hurt_server(world, source, amount)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GHAST_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GHAST_DEATH)
    }

    fn sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Mob::mob_ai_step(self, entity)
    }

    fn travel(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        let speed = FLYING_SPEED;
        self.travel_flying(entity, input, speed, speed, speed)
    }
}

impl Mob for GhastEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_GHAST_AMBIENT)
    }

    fn tick_move_control(&self) {
        let mut control = *self.move_control.lock();
        control.tick(self, false);
        *self.move_control.lock() = control;
    }

    fn max_spawn_cluster_size(&self) -> i32 {
        MAX_SPAWN_CLUSTER_SIZE
    }

    fn mob_leash_elastic_distance(&self) -> f64 {
        LEASH_ELASTIC_DISTANCE
    }

    fn mob_leash_snap_distance(&self) -> f64 {
        LEASH_SNAP_DISTANCE
    }
}

impl PathfinderMob for GhastEntity {}

#[cfg(test)]
mod tests;
