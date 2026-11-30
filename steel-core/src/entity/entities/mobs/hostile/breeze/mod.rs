//! Vanilla `Breeze`: a trial chamber mob that slides, leaps and shoots wind charges.

mod ai;
mod behaviors;
mod sensor;

use std::sync::{Arc, Weak};

use ai::BreezeAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::BreezeEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::enchantment_helper;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::brain::{Activity, BrainProvider};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::projectile::Projectile;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityMovementEmission, EntityPose, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, Monster, PathfinderMob, ProjectileDeflection,
    SharedEntity, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, World};

/// Vanilla `Breeze.xpReward`.
const XP_REWARD: i32 = 10;
/// Vanilla `FALL_DISTANCE_SOUND_TRIGGER_THRESHOLD`, in blocks.
const FALL_DISTANCE_SOUND_TRIGGER_THRESHOLD: f64 = 3.0;
/// Vanilla `getMaxHeadYRot`.
const MAX_HEAD_Y_ROT: f32 = 30.0;
/// Vanilla `getHeadRotSpeed`.
const HEAD_ROT_SPEED: f32 = 25.0;
/// Vanilla `getFiringYPosition`: this far above the middle of the body.
const FIRING_Y_OFFSET: f64 = 0.3;
/// Vanilla `withinInnerCircleRange`: `BreezeAi.JUMP_CIRCLE_INNER_RADIUS` across and ten up.
const INNER_CIRCLE_HORIZONTAL: f64 = 4.0;
const INNER_CIRCLE_VERTICAL: f64 = 10.0;
const NEVER_PATH_MALUS: f32 = -1.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

static BRAIN_SENSORS: [SensorType<BreezeEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::nearest_players(),
    sensor::breeze_attack_entity_sensor(),
];
static BRAIN_PROVIDER: BrainProvider<BreezeEntity> =
    BrainProvider::new(&BRAIN_SENSORS, BreezeAi::activities);

/// A breeze.
#[entity_behavior(class = "Breeze", spawn_rule)]
pub struct BreezeEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<BreezeEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies BreezeEntity.
unsafe impl DowncastType for BreezeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/breeze");
}

impl BreezeEntity {
    /// Vanilla `SpawnPlacements`: `Monster.checkAnyLightMonsterSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_any_light_monster_spawn_rules;

    /// Creates a new breeze.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved breeze.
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
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::OnTopOfTrapdoor, NEVER_PATH_MALUS);
            malus.set(PathType::Fire, NEVER_PATH_MALUS);
        }
        let mut entity_data = BreezeEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let breeze = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
        };
        breeze.set_xp_reward(XP_REWARD);
        BRAIN_PROVIDER.make_brain(breeze.living_base.brain());
        let brain = breeze.living_base.brain();
        brain.set_default_activity(Activity::FIGHT);
        brain.use_default_activity();
        breeze
    }

    /// Vanilla `getHurtBy`: the living entity that last hurt it.
    #[must_use]
    pub fn hurt_by(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::HURT_BY)
            .and_then(|source| source.causing_entity().cloned())
            .filter(|entity| entity.as_living_entity().is_some())
    }

    /// Vanilla `withinInnerCircleRange`: `target` is close around its block's center.
    #[must_use]
    pub fn within_inner_circle_range(&self, target: DVec3) -> bool {
        let center = self.block_position().get_center();
        let delta = center - target;
        delta.x * delta.x + delta.z * delta.z < INNER_CIRCLE_HORIZONTAL * INNER_CIRCLE_HORIZONTAL
            && delta.y.abs() < INNER_CIRCLE_VERTICAL
    }

    /// Vanilla `getFiringYPosition`.
    #[must_use]
    pub fn firing_y_position(&self) -> f64 {
        self.position().y + f64::from(self.base().dimensions().height) / 2.0 + FIRING_Y_OFFSET
    }
}

impl Entity for BreezeEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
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

    /// Vanilla `deflection`: reflects projectiles other than wind charges, with a sound.
    fn deflection(&self, projectile: &dyn Projectile) -> ProjectileDeflection {
        let projectile_type = projectile.entity_type();
        if projectile_type == &vanilla_entities::BREEZE_WIND_CHARGE
            || projectile_type == &vanilla_entities::WIND_CHARGE
        {
            return ProjectileDeflection::None;
        }
        if !REGISTRY
            .entity_types
            .is_in_tag(self.entity_type, &EntityTypeTag::DEFLECTS_PROJECTILES)
        {
            return ProjectileDeflection::None;
        }
        if let Some(world) = self.level() {
            world.play_sound_at(
                &sound_events::ENTITY_BREEZE_DEFLECT,
                self.sound_source(),
                self.position(),
                SOUND_VOLUME,
                SOUND_PITCH,
                None,
            );
        }
        ProjectileDeflection::Reverse
    }

    fn get_fluid_jump_threshold(&self) -> f64 {
        self.get_eye_height()
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::Events
    }

    /// Vanilla `causeFallDamage`: a long fall lands with a thud.
    fn cause_fall_damage(
        self: Arc<Self>,
        fall_distance: f64,
        damage_modifier: f32,
        source: &DamageSource,
    ) -> bool {
        if fall_distance > FALL_DISTANCE_SOUND_TRIGGER_THRESHOLD {
            self.play_sound(&sound_events::ENTITY_BREEZE_LAND, SOUND_VOLUME, SOUND_PITCH);
        }
        self.cause_living_fall_damage(fall_distance, damage_modifier, source)
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
    }
}

impl LivingEntity for BreezeEntity {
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

    /// Vanilla `isInvulnerableTo`: breezes never hurt each other.
    fn is_invulnerable_to(&self, _world: &World, source: &DamageSource) -> bool {
        source
            .causing_entity()
            .is_some_and(|entity| entity.entity_type() == &vanilla_entities::BREEZE)
            || self.default_is_invulnerable_to(source)
            || enchantment_helper::is_immune_to_damage(self, source)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_BREEZE_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_BREEZE_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for BreezeEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `getTarget`: the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()))
    }

    /// Vanilla `canAttack`: only players and iron golems.
    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        let target_type = target.entity_type();
        (target_type == &vanilla_entities::PLAYER || target_type == &vanilla_entities::IRON_GOLEM)
            && self.mob_can_attack(target)
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        BreezeAi::update_activity(self);
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_Y_ROT
    }

    fn head_rot_speed(&self) -> f32 {
        HEAD_ROT_SPEED
    }

    /// Vanilla `getAmbientSound`.
    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.on_ground() {
            &sound_events::ENTITY_BREEZE_IDLE_GROUND
        } else {
            &sound_events::ENTITY_BREEZE_IDLE_AIR
        })
    }

    /// Vanilla `playAmbientSound` plays it with `playLocalSound`, which does nothing on a
    /// server, so a breeze sends no ambient sound.
    fn play_ambient_sound(&self) {}
}

impl Monster for BreezeEntity {}

impl PathfinderMob for BreezeEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        self.get_walk_target_value_monster(pos, level)
    }
}

#[cfg(test)]
mod tests;
