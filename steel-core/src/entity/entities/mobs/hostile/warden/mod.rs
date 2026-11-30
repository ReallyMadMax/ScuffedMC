//! Vanilla `Warden`: a blind deep-dark guardian that hunts by vibration and smell.

mod ai;
mod behaviors;
mod sensor;
mod vibrations;

use std::slice;
use std::sync::{Arc, Weak};

use ai::WardenAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::WardenEntityData;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};
use vibrations::WardenVibrations;

use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entity_selector::no_creative_or_spectator;
use crate::entity::mob::do_hurt_target_default;
use crate::entity::monster::warden::{AngerLevel, AngerManagement, apply_darkness_around};

use crate::enchantment_helper;
use crate::entity::pushing::EntityPush;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityEventSource as _, EntityPose, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster, PathfinderMob,
    SharedEntity, SpawnGroupData, SpawnRule, aabb_contains_any_liquid, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::explosion::Explosion;
use crate::world::game_event::DynamicGameEventListener;
use crate::world::game_event::vibrations::{
    VibrationData, VibrationListener, VibrationSystem, ticker,
};
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `Warden.DARKNESS_INTERVAL`: ticks between darkness pulses.
const DARKNESS_INTERVAL: i32 = 120;
/// Vanilla `Warden.DARKNESS_RADIUS`, in blocks.
const DARKNESS_RADIUS: i32 = 20;
/// Vanilla `Warden.ANGERMANAGEMENT_TICK_DELAY`: ticks between anger cool-downs.
const ANGER_MANAGEMENT_TICK_DELAY: i32 = 20;
/// Vanilla `Warden.DEFAULT_ANGER`: anger from a vibration or a bump.
pub(crate) const DEFAULT_ANGER: i32 = 35;
/// Vanilla `Warden.PROJECTILE_ANGER`: anger from a first projectile.
const PROJECTILE_ANGER: i32 = 10;
/// Vanilla `Warden.ON_HURT_ANGER_BOOST`: anger on top of angry when hurt.
const ON_HURT_ANGER_BOOST: i32 = 20;
/// Vanilla `Warden.RECENT_PROJECTILE_TICK_THRESHOLD`.
const RECENT_PROJECTILE_TICKS: i64 = 100;
/// Vanilla `Warden.TOUCH_COOLDOWN_TICKS`.
const TOUCH_COOLDOWN_TICKS: i64 = 20;
/// Vanilla `Warden.PROJECTILE_ANGER_DISTANCE`, in blocks.
const PROJECTILE_ANGER_DISTANCE: f64 = 30.0;
/// Vanilla `Warden.VIBRATION_COOLDOWN_TICKS`.
const VIBRATION_COOLDOWN_TICKS: i64 = 40;
/// Vanilla `Warden.TIME_TO_USE_MELEE_UNTIL_SONIC_BOOM`.
const TIME_TO_USE_MELEE_UNTIL_SONIC_BOOM: i32 = 200;
/// A melee hit delays the next sonic boom this long.
const MELEE_SONIC_BOOM_COOLDOWN: i32 = 40;
/// Vanilla `hurtServer`: an indirect attacker this close is still fought.
const HURT_BY_INDIRECT_ATTACKER_RANGE: f64 = 5.0;
/// Vanilla `finalizeSpawn`: a new warden waits this long before it may dig away.
const SPAWN_DIG_COOLDOWN: i64 = 1200;
/// Vanilla `getDefaultDimensions`: the height while digging or emerging.
const DIGGING_HEIGHT: f32 = 1.0;
/// Vanilla `getAddEntityPacket`: spawn data marking an emerging warden.
const EMERGING_SPAWN_DATA: i32 = 1;
const SOUND_VOLUME: f32 = 4.0;
const STEP_VOLUME: f32 = 10.0;
const STEP_PITCH: f32 = 1.0;
const ATTACK_IMPACT_VOLUME: f32 = 10.0;
const LISTENING_VOLUME: f32 = 10.0;
const AGITATED_VOLUME: f32 = 5.0;
const AGITATED_PITCH: f32 = 1.0;
/// Vanilla `nextStep`: `moveDist + 0.55`.
const STEP_DISTANCE: f32 = 0.55;
/// Vanilla `getSecondsToDisableBlocking`.
const SECONDS_TO_DISABLE_BLOCKING: f32 = 5.0;
const DAMAGING_MALUS: f32 = 8.0;
const POWDER_SNOW_MALUS: f32 = 8.0;
const LAVA_MALUS: f32 = 8.0;
const OPEN_MALUS: f32 = 0.0;
/// Vanilla `Entity.closerThan(entity, horizontal, vertical)` bounds of the sonic boom.
pub(crate) const SONIC_BOOM_DISTANCE_XZ: f64 = 15.0;
pub(crate) const SONIC_BOOM_DISTANCE_Y: f64 = 20.0;

static BRAIN_SENSORS: [SensorType<WardenEntity>; 2] = [
    SensorType::nearest_players(),
    sensor::warden_entity_sensor(),
];
static BRAIN_MEMORIES: [memory::MemoryKey; 4] = [
    memory::NEAREST_VISIBLE_NEMESIS.key(),
    memory::RECENT_PROJECTILE.key(),
    memory::TOUCH_COOLDOWN.key(),
    memory::VIBRATION_COOLDOWN.key(),
];
static BRAIN_PROVIDER: BrainProvider<WardenEntity> =
    BrainProvider::with_memories(&BRAIN_MEMORIES, &BRAIN_SENSORS, WardenAi::activities);

/// A warden.
#[entity_behavior(class = "Warden", spawn_rule)]
pub struct WardenEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<WardenEntityData>,
    anger: SyncMutex<AngerManagement>,
    vibrations: Arc<WardenVibrations>,
    dynamic_vibration_listener: DynamicGameEventListener,
}

// SAFETY: The owner-scoped type key uniquely identifies WardenEntity.
unsafe impl DowncastType for WardenEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/warden");
}

impl WardenEntity {
    /// Vanilla `SpawnPlacements`: `Monster.checkMonsterSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new warden.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, Weak::clone(&world)),
            entity_type,
            world,
        )
    }

    /// Loads a saved warden.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        let world = Weak::clone(&load.world);
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            world,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef, world: Weak<World>) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        {
            let mut navigation = mob_base.navigation().lock();
            navigation.set_can_float(true);
            navigation.set_horizontal_step_distance(true);
        }
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::UnpassableRail, OPEN_MALUS);
            malus.set(PathType::Damaging, DAMAGING_MALUS);
            malus.set(PathType::PowderSnow, POWDER_SNOW_MALUS);
            malus.set(PathType::Lava, LAVA_MALUS);
            malus.set(PathType::Fire, OPEN_MALUS);
            malus.set(PathType::FireInNeighbor, OPEN_MALUS);
        }
        let mut entity_data = WardenEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let id = base.id();
        let vibrations = Arc::new(WardenVibrations::new(id, entity_type.dimensions.eye_height));
        let system: Weak<dyn VibrationSystem> = Arc::downgrade(&vibrations) as Weak<_>;
        let listener = Arc::new(VibrationListener::new(system, world));

        let warden = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            anger: SyncMutex::new(AngerManagement::default()),
            vibrations,
            dynamic_vibration_listener: DynamicGameEventListener::new(listener),
        };
        warden.set_xp_reward(warden.default_xp_reward_monster());
        BRAIN_PROVIDER.make_brain(warden.living_base.brain());
        warden
    }

    /// Vanilla `isDiggingOrEmerging`.
    #[must_use]
    pub fn is_digging_or_emerging(&self) -> bool {
        matches!(self.pose(), EntityPose::Digging | EntityPose::Emerging)
    }

    /// Vanilla `getClientAngerLevel`.
    #[must_use]
    pub fn client_anger_level(&self) -> i32 {
        *self.entity_data.lock().client_anger_level.get()
    }

    fn sync_client_anger_level(&self) {
        let anger = self.active_anger();
        self.entity_data.lock().client_anger_level.set(anger);
    }

    /// Vanilla `canTargetEntity`.
    #[must_use]
    pub fn can_target_entity(&self, entity: &dyn Entity) -> bool {
        let Some(living) = entity.as_living_entity() else {
            return false;
        };
        let same_level = match (self.level(), entity.level()) {
            (Some(own), Some(other)) => Arc::ptr_eq(&own, &other),
            _ => false,
        };
        same_level
            && no_creative_or_spectator(entity)
            && !self.is_allied_to(entity)
            && entity.entity_type() != &vanilla_entities::ARMOR_STAND
            && entity.entity_type() != &vanilla_entities::WARDEN
            && !entity.is_invulnerable()
            && !living.is_dead_or_dying()
            && self.level().is_some_and(|world| {
                world
                    .world_border_snapshot()
                    .is_within_bounds(entity.bounding_box())
            })
    }

    /// Vanilla `getAngerLevel`.
    #[must_use]
    pub fn anger_level(&self) -> AngerLevel {
        AngerLevel::by_anger(self.active_anger())
    }

    fn active_anger(&self) -> i32 {
        let target = self.target();
        self.anger.lock().active_anger(target.as_deref())
    }

    /// Vanilla `clearAnger`.
    pub fn clear_anger(&self, entity: &dyn Entity) {
        self.anger.lock().clear_anger(entity);
    }

    /// Vanilla `increaseAngerAt(entity)`: the default anger, with the listening sound.
    pub fn increase_anger_at_default(&self, entity: Option<&SharedEntity>) {
        self.increase_anger_at(entity, DEFAULT_ANGER, true);
    }

    /// Vanilla `increaseAngerAt`.
    pub fn increase_anger_at(&self, entity: Option<&SharedEntity>, amount: i32, play_sound: bool) {
        let Some(entity) = entity else {
            return;
        };
        if self.is_no_ai() || !self.can_target_entity(entity.as_ref()) {
            return;
        }
        WardenAi::set_dig_cooldown(self);
        let maybe_switch_target = self
            .target()
            .is_none_or(|target| target.entity_type() != &vanilla_entities::PLAYER);
        let new_anger = self.anger.lock().increase_anger(entity, amount);
        if entity.entity_type() == &vanilla_entities::PLAYER
            && maybe_switch_target
            && AngerLevel::by_anger(new_anger).is_angry()
        {
            self.living_base
                .brain()
                .erase_memory(&memory::ATTACK_TARGET);
        }
        if play_sound {
            self.play_listening_sound();
        }
    }

    fn play_listening_sound(&self) {
        if self.pose() != EntityPose::Roaring {
            self.play_sound(
                self.anger_level().listening_sound(),
                LISTENING_VOLUME,
                self.voice_pitch(),
            );
        }
    }

    /// Vanilla `getEntityAngryAt`: the suspect it hunts once angry.
    #[must_use]
    pub fn entity_angry_at(&self) -> Option<SharedEntity> {
        if !self.anger_level().is_angry() {
            return None;
        }
        self.anger
            .lock()
            .active_entity(|entity| self.can_target_entity(entity))
    }

    /// Vanilla `setAttackTarget`.
    pub fn set_attack_target(&self, target: &SharedEntity) {
        let Some(handle) = memory::LivingEntityHandle::new(SharedEntity::clone(target)) else {
            return;
        };
        let brain = self.living_base.brain();
        brain.erase_memory(&memory::ROAR_TARGET);
        brain.set_memory(&memory::ATTACK_TARGET, handle);
        brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        behaviors::SonicBoom::set_cooldown(self, TIME_TO_USE_MELEE_UNTIL_SONIC_BOOM);
    }

    /// Vanilla `Entity.closerThan(entity, horizontal, vertical)`.
    #[must_use]
    pub fn closer_than_xz_y(&self, other: &dyn Entity, horizontal: f64, vertical: f64) -> bool {
        let delta = other.position() - self.position();
        delta.x * delta.x + delta.z * delta.z < horizontal * horizontal
            && delta.y * delta.y < vertical * vertical
    }

    fn closer_than(&self, other: &dyn Entity, distance: f64) -> bool {
        other.position().distance_squared(self.position()) < distance * distance
    }

    /// Vanilla `VibrationUser.onReceiveVibration`, run once the vibration arrives.
    fn on_receive_vibration(
        &self,
        world: &World,
        pos: BlockPos,
        source_entity: Option<SharedEntity>,
        projectile_owner: Option<SharedEntity>,
    ) {
        if self.is_dead_or_dying() {
            return;
        }
        let brain = self.living_base.brain();
        brain.set_memory_with_expiry(&memory::VIBRATION_COOLDOWN, (), VIBRATION_COOLDOWN_TICKS);
        self.broadcast_entity_event(EntityStatus::TendrilsShiver);
        self.play_sound(
            &sound_events::ENTITY_WARDEN_TENDRIL_CLICKS,
            AGITATED_VOLUME,
            self.voice_pitch(),
        );

        let mut suspicious_pos = pos;
        if let Some(owner) = &projectile_owner {
            if self.closer_than(owner.as_ref(), PROJECTILE_ANGER_DISTANCE) {
                if brain.has_memory_value(&memory::RECENT_PROJECTILE) {
                    if self.can_target_entity(owner.as_ref()) {
                        suspicious_pos = owner.block_position();
                    }
                    self.increase_anger_at_default(Some(owner));
                } else {
                    self.increase_anger_at(Some(owner), PROJECTILE_ANGER, true);
                }
            }
            brain.set_memory_with_expiry(&memory::RECENT_PROJECTILE, (), RECENT_PROJECTILE_TICKS);
        } else {
            self.increase_anger_at_default(source_entity.as_ref());
        }

        if !self.anger_level().is_angry() {
            let active = self
                .anger
                .lock()
                .active_entity(|entity| self.can_target_entity(entity));
            let source_is_active = match (&active, &source_entity) {
                (Some(active), Some(source)) => active.id() == source.id(),
                _ => false,
            };
            if projectile_owner.is_some() || active.is_none() || source_is_active {
                WardenAi::set_disturbance_location(self, world, suspicious_pos);
            }
        }
    }
}

impl Entity for WardenEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `tick`: hears vibrations, and a persistent warden never digs away.
    fn tick(self: Arc<Self>) {
        if let Some(world) = self.level() {
            ticker::tick(
                &world,
                self.vibrations.vibration_data(),
                self.vibrations.vibration_user(),
            );
            if self.is_persistence_required() || self.requires_custom_persistence() {
                WardenAi::set_dig_cooldown(&self);
            }
        }
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    /// Vanilla `getDefaultDimensions`: a fixed one-block height while in the ground.
    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        if self.is_digging_or_emerging() {
            return EntityDimensions::with_default_eye_height(
                self.entity_type.dimensions.width,
                DIGGING_HEIGHT,
            );
        }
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

    fn spawn_data(&self) -> i32 {
        if self.pose() == EntityPose::Emerging {
            EMERGING_SPAWN_DATA
        } else {
            0
        }
    }

    fn can_ride(&self, _vehicle: &dyn Entity) -> bool {
        false
    }

    fn is_pushable(&self) -> bool {
        !self.is_digging_or_emerging() && self.default_is_pushable()
    }

    fn ignore_explosion(&self, _explosion: &dyn Explosion) -> bool {
        self.is_digging_or_emerging()
    }

    fn dampens_vibrations(&self) -> bool {
        true
    }

    fn next_step(&self) -> f32 {
        self.base().movement_progress().move_dist() + STEP_DISTANCE
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_WARDEN_STEP, STEP_VOLUME, STEP_PITCH);
    }

    fn update_dynamic_game_event_listener(
        &self,
        world: &World,
        action: fn(&DynamicGameEventListener, &World),
    ) {
        action(&self.dynamic_vibration_listener, world);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert("anger", NbtTag::Compound(self.anger.lock().save()));
        nbt.insert(
            VibrationData::NBT_TAG_KEY,
            NbtTag::Compound(self.vibrations.vibration_data().lock().save()),
        );
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        *self.anger.lock() = nbt
            .compound("anger")
            .map_or_else(AngerManagement::default, |anger| {
                AngerManagement::load(&anger)
            });
        self.sync_client_anger_level();
        *self.vibrations.vibration_data().lock() = nbt
            .compound(VibrationData::NBT_TAG_KEY)
            .and_then(|data| VibrationData::load(&data))
            .unwrap_or_default();
    }
}

impl LivingEntity for WardenEntity {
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

    /// Vanilla `isInvulnerableTo`: nothing but invulnerability-bypassing damage hurts it
    /// in the ground.
    fn is_invulnerable_to(&self, _world: &World, source: &DamageSource) -> bool {
        (self.is_digging_or_emerging() && !source.bypasses_invulnerability())
            || self.default_is_invulnerable_to(source)
            || enchantment_helper::is_immune_to_damage(self, source)
    }

    /// Vanilla `hurtServer`: anger at the attacker, and a fight with a close or direct one.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let was_hurt = self.default_hurt_server(world, source, amount);
        if !self.is_no_ai() && !self.is_digging_or_emerging() {
            let attacker = source.causing_entity().cloned();
            self.increase_anger_at(
                attacker.as_ref(),
                AngerLevel::Angry.minimum_anger() + ON_HURT_ANGER_BOOST,
                false,
            );
            if let Some(attacker) = attacker
                && !self
                    .living_base
                    .brain()
                    .has_memory_value(&memory::ATTACK_TARGET)
                && attacker.as_living_entity().is_some()
                && (source.is_direct()
                    || self.closer_than(attacker.as_ref(), HURT_BY_INDIRECT_ATTACKER_RANGE))
            {
                self.set_attack_target(&attacker);
            }
        }
        was_hurt
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WARDEN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WARDEN_DEATH)
    }

    fn sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    fn get_seconds_to_disable_blocking(&self) -> f32 {
        SECONDS_TO_DISABLE_BLOCKING
    }

    /// Vanilla `doPush`: a bump angers it and marks where it was touched.
    fn push_entities_in_order(&self, entities: &[SharedEntity]) {
        for entity in entities {
            if !self.is_no_ai()
                && !self
                    .living_base
                    .brain()
                    .has_memory_value(&memory::TOUCH_COOLDOWN)
            {
                self.living_base.brain().set_memory_with_expiry(
                    &memory::TOUCH_COOLDOWN,
                    (),
                    TOUCH_COOLDOWN_TICKS,
                );
                self.increase_anger_at_default(Some(entity));
                if let Some(world) = self.level() {
                    WardenAi::set_disturbance_location(self, &world, entity.block_position());
                }
            }
            EntityPush::push_entities_in_order(
                self.as_entity_event_source(),
                slice::from_ref(entity),
            );
        }
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for WardenEntity {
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

    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        self.can_target_entity(target.as_entity_event_source())
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        let tick_count = self.tick_count();
        if (tick_count + self.id()) % DARKNESS_INTERVAL == 0 {
            apply_darkness_around(&world, self.position(), Some(self), DARKNESS_RADIUS);
        }
        if tick_count % ANGER_MANAGEMENT_TICK_DELAY == 0 {
            self.anger
                .lock()
                .tick(&world, |suspect| self.can_target_entity(suspect));
            self.sync_client_anger_level();
        }
        WardenAi::update_activity(self);
    }

    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        self.broadcast_entity_event(EntityStatus::StartAttacking);
        self.play_sound(
            &sound_events::ENTITY_WARDEN_ATTACK_IMPACT,
            ATTACK_IMPACT_VOLUME,
            self.voice_pitch(),
        );
        behaviors::SonicBoom::set_cooldown(self, MELEE_SONIC_BOOM_COOLDOWN);
        do_hurt_target_default(self, entity, world, target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        (self.pose() != EntityPose::Roaring && !self.is_digging_or_emerging())
            .then(|| self.anger_level().ambient_sound())
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    /// Vanilla `checkSpawnObstruction`: also no collision in its full standing box.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        !aabb_contains_any_liquid(level, self.bounding_box())
            && level.is_unobstructed(self.as_entity_event_source())
            && level.no_collision(self.entity_type.spawn_aabb(
                self.position().x,
                self.position().y,
                self.position().z,
            ))
    }

    /// Vanilla `finalizeSpawn`: a summoned warden rises out of the ground.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let brain = self.living_base.brain();
        brain.set_memory_with_expiry(&memory::DIG_COOLDOWN, (), SPAWN_DIG_COOLDOWN);
        if spawn_reason == EntitySpawnReason::Triggered {
            self.set_pose(EntityPose::Emerging);
            brain.set_memory_with_expiry(&memory::IS_EMERGING, (), i64::from(ai::EMERGE_DURATION));
            self.play_sound(
                &sound_events::ENTITY_WARDEN_AGITATED,
                AGITATED_VOLUME,
                AGITATED_PITCH,
            );
        }
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }
}

impl Monster for WardenEntity {}

impl PathfinderMob for WardenEntity {
    fn get_walk_target_value_in(&self, _pos: BlockPos, _level: &dyn LevelReader) -> f32 {
        0.0
    }
}

#[cfg(test)]
mod tests;
