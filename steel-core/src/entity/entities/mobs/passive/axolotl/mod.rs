//! Vanilla `Axolotl`: a brain-driven amphibian of lush caves that hunts fish, plays dead
//! when hurt and fits in a bucket.

mod ai;
mod play_dead;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use ai::AxolotlAi;
use glam::DVec3;
use play_dead::TOTAL_PLAYDEAD_TIME;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::AXOLOTL_VARIANT;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::entity_variant::AxolotlVariant;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::AxolotlEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_damage_types,
    vanilla_items, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Downcast as _, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::EntityEventSource as _;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::{SmoothSwimmingLookControl, SmoothSwimmingMoveControl};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, Bucketable,
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, MobEffectInstance, MoverType, PathfinderMob,
    SharedEntity, SpawnGroupData, SpawnRule, bucket_mob_pickup, load_default_data_from_bucket_tag,
    save_default_data_to_bucket_tag, sync_dirty_mob_effects, update_bucket_entity_data,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::player::player_inventory::Prediction;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

const VARIANT_TAG: &str = "Variant";
const FROM_BUCKET_TAG: &str = "FromBucket";
const AGE_TAG: &str = "Age";
const AGE_LOCKED_TAG: &str = "AgeLocked";
const HUNTING_COOLDOWN_TAG: &str = "HuntingCooldown";
/// Vanilla `Axolotl.AXOLOTL_TOTAL_AIR_SUPPLY`, in ticks.
const AXOLOTL_TOTAL_AIR_SUPPLY: i32 = 6000;
/// Vanilla `Axolotl.REHYDRATE_AIR_SUPPLY`, in ticks.
const REHYDRATE_AIR_SUPPLY: i32 = 1800;
/// Damage a dry axolotl takes once its air runs out.
const DRY_OUT_DAMAGE: f32 = 2.0;
/// Vanilla `Axolotl.RARE_VARIANT_CHANCE`: one in this many offspring is a rare variant.
const RARE_VARIANT_CHANCE: i32 = 1200;
/// Vanilla `Axolotl.finalizeSpawn`: a group's members from this one on are babies.
const BABY_GROUP_SIZE: i32 = 2;
/// Vanilla `Axolotl.hurtServer`: a hit makes the axolotl play dead one time in this many...
const PLAY_DEAD_CHANCE: i32 = 3;
/// ...when a roll below this many is below the damage, or it is below this much health.
const PLAY_DEAD_DAMAGE_ROLL_BOUND: i32 = 3;
const PLAY_DEAD_HEALTH_FRACTION: f32 = 0.5;
/// Vanilla `Axolotl.PLAYER_REGEN_DETECTION_RANGE`: kills by players this close earn a buff.
const PLAYER_REGEN_DETECTION_RANGE: f64 = 20.0;
/// Vanilla `applySupportingEffects`: each kill adds this much regeneration, in ticks...
const REGEN_BUFF_BASE_DURATION: i32 = 100;
/// ...up to this much.
const REGEN_BUFF_MAX_DURATION: i32 = 2400;
const REGEN_BUFF_AMPLIFIER: i32 = 0;
/// Vanilla `getMaxHeadXRot` and `getMaxHeadYRot`.
const MAX_HEAD_ROT: f32 = 1.0;
const ATTACK_SOUND_VOLUME: f32 = 1.0;
const ATTACK_SOUND_PITCH: f32 = 1.0;
const WATER_TRAVEL_DRAG: f64 = 0.9;
const WATER_MALUS: f32 = 0.0;
const DEFAULT_STEP_HEIGHT: f32 = 1.0;
/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.375;
const BABY_HEIGHT: f32 = 0.21;
const BABY_EYE_HEIGHT: f32 = 0.093_75;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.1875, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);

/// Vanilla `AxolotlMoveControl`: `SmoothSwimmingMoveControl(85, 10, 0.1F, 0.5F, false)`.
static MOVE_CONTROL: SmoothSwimmingMoveControl =
    SmoothSwimmingMoveControl::new(85, 10, 0.1, 0.5, false);
/// Vanilla `AxolotlLookControl`: `SmoothSwimmingLookControl(20)`.
static LOOK_CONTROL: SmoothSwimmingLookControl = SmoothSwimmingLookControl::new(20);
static BRAIN_SENSORS: [SensorType<AxolotlEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_adult(),
    SensorType::hurt_by(),
    SensorType::axolotl_attackables(),
    SensorType::food_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<AxolotlEntity> =
    BrainProvider::new(&BRAIN_SENSORS, AxolotlAi::activities);

/// Vanilla `Axolotl.AxolotlGroupData`: a natural spawn group of axolotls in either of two
/// common variants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxolotlGroupData {
    /// Vanilla `super(false)`: no random baby roll, babies come from the group size.
    ageable: AgeableMobGroupData,
    types: [AxolotlVariant; 2],
}

impl AxolotlGroupData {
    const fn new(types: [AxolotlVariant; 2]) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_should_spawn_baby(false),
            types,
        }
    }

    /// The group's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }

    fn variant(&self, random: &mut impl Random) -> AxolotlVariant {
        self.types[random.next_i32_bounded(self.types.len() as i32) as usize]
    }
}

/// An axolotl.
#[entity_behavior(class = "Axolotl", spawn_rule)]
pub struct AxolotlEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<AxolotlEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies AxolotlEntity.
unsafe impl DowncastType for AxolotlEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/axolotl");
}

impl AxolotlEntity {
    /// Vanilla `Axolotl.checkAxolotlSpawnRules`: on a spawnable floor such as clay.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::AXOLOTLS_SPAWNABLE_ON)
    };

    /// Creates a new axolotl, its air full (vanilla defines the air supply from
    /// `getMaxAirSupply`).
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        let axolotl = Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        );
        axolotl.set_air_supply(AXOLOTL_TOTAL_AIR_SUPPLY);
        axolotl
    }

    /// Loads a saved axolotl.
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
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, WATER_MALUS);
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::Amphibious);
        let mut entity_data = AxolotlEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let axolotl = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(axolotl.living_base.brain());
        axolotl
    }

    /// The axolotl's color.
    #[must_use]
    pub fn variant(&self) -> AxolotlVariant {
        AxolotlVariant::by_id(*self.entity_data.lock().variant.get())
    }

    /// Sets the axolotl's color.
    pub fn set_variant(&self, variant: AxolotlVariant) {
        self.entity_data.lock().variant.set(variant.id());
    }

    /// Whether the axolotl is playing dead.
    #[must_use]
    pub fn is_playing_dead(&self) -> bool {
        *self.entity_data.lock().playing_dead.get()
    }

    /// Starts or stops the play-dead act.
    pub fn set_playing_dead(&self, playing_dead: bool) {
        self.entity_data.lock().playing_dead.set(playing_dead);
    }

    /// Vanilla `Variant.getCommonSpawnVariant`.
    fn common_spawn_variant(random: &mut impl Random) -> AxolotlVariant {
        Self::spawn_variant(random, true)
    }

    /// Vanilla `Variant.getRareSpawnVariant`.
    fn rare_spawn_variant(random: &mut impl Random) -> AxolotlVariant {
        Self::spawn_variant(random, false)
    }

    /// Vanilla `Variant.getSpawnVariant`: a uniform pick among the common or rare variants.
    fn spawn_variant(random: &mut impl Random, common: bool) -> AxolotlVariant {
        let variants: Vec<_> = AxolotlVariant::VALUES
            .into_iter()
            .filter(|variant| variant.is_common() == common)
            .collect();
        variants[random.next_i32_bounded(variants.len() as i32) as usize]
    }

    /// The variant of a baby of parents `own` and `partner` (vanilla `getBreedOffspring`):
    /// rarely a rare variant, otherwise either parent's.
    #[must_use]
    pub fn breed_variant(
        own: AxolotlVariant,
        partner: AxolotlVariant,
        random: &mut impl Random,
    ) -> AxolotlVariant {
        if random.next_i32_bounded(RARE_VARIANT_CHANCE) == 0 {
            Self::rare_spawn_variant(random)
        } else if random.next_bool() {
            own
        } else {
            partner
        }
    }

    /// Vanilla `Axolotl.hurtServer`'s roll: whether a survivable hit of `damage` from an
    /// attacker makes this axolotl, swimming and not already acting, play dead.
    #[must_use]
    pub fn should_play_dead(
        &self,
        source: &DamageSource,
        damage: f32,
        random: &mut impl Random,
    ) -> bool {
        let health = self.get_health();
        !self.is_no_ai()
            && random.next_i32_bounded(PLAY_DEAD_CHANCE) == 0
            && ((random.next_i32_bounded(PLAY_DEAD_DAMAGE_ROLL_BOUND) as f32) < damage
                || health / self.get_max_health() < PLAY_DEAD_HEALTH_FRACTION)
            && damage < health
            && self.is_in_water()
            && (source.causing_entity().is_some() || source.direct_entity().is_some())
            && !self.is_playing_dead()
    }

    /// Vanilla `Axolotl.onStopAttacking`: when the hunt ends with the target dead at a
    /// nearby player's hand, that player is helped.
    fn on_stop_attacking(world: &Arc<World>, body: &Self, target: &LivingEntityHandle) {
        let Some(target) = target.living() else {
            return;
        };
        if !target.is_dead_or_dying() {
            return;
        }
        let Some(last_damage) = target.last_damage_source() else {
            return;
        };
        let Some(killer) = last_damage.causing_entity() else {
            return;
        };
        let Some(player) = killer.as_player() else {
            return;
        };
        let range = body.bounding_box().inflate(PLAYER_REGEN_DETECTION_RANGE);
        let in_range = !world
            .get_entities_of_class_matching(&range, |entity| {
                entity.id() == player.id() && !entity.is_spectator()
            })
            .is_empty();
        if in_range {
            body.apply_supporting_effects(player);
        }
    }

    /// Vanilla `applySupportingEffects`: heals `player` for a kill, stacking up to two
    /// minutes of regeneration, and lifts their mining fatigue.
    pub fn apply_supporting_effects(&self, player: &Player) {
        let regeneration = player.mob_effect(vanilla_mob_effects::REGENERATION);
        if regeneration
            .as_ref()
            .is_none_or(|effect| effect.ends_within(REGEN_BUFF_MAX_DURATION - 1))
        {
            let previous_duration = regeneration.map_or(0, |effect| effect.duration());
            let duration =
                REGEN_BUFF_MAX_DURATION.min(REGEN_BUFF_BASE_DURATION + previous_duration);
            let _ = player.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::REGENERATION,
                    duration,
                    REGEN_BUFF_AMPLIFIER,
                ),
                Some(self),
            );
        }
        let _ = player.remove_mob_effect(vanilla_mob_effects::MINING_FATIGUE);
    }

    /// Vanilla `Axolotl.rehydrate`: a splash of water restores some air.
    pub fn rehydrate(&self) {
        let air_supply = self.air_supply() + REHYDRATE_AIR_SUPPLY;
        self.set_air_supply(air_supply.min(self.max_air_supply()));
    }

    /// Vanilla `Axolotl.handleAirSupply`: out of water and rain an axolotl dries out.
    fn handle_air_supply(&self, pre_tick_air_supply: i32) {
        if !LivingEntity::is_alive(self) || self.is_in_water_or_rain() {
            self.set_air_supply(self.max_air_supply());
            return;
        }
        self.set_air_supply(pre_tick_air_supply - 1);
        if self.should_take_drowning_damage()
            && let Some(world) = self.level()
        {
            self.set_air_supply(0);
            self.hurt_server(
                &world,
                &DamageSource::environment(&vanilla_damage_types::DRY_OUT),
                DRY_OUT_DAMAGE,
            );
        }
    }

    fn is_axolotl_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::AXOLOTL_FOOD)
    }

    /// A runtime-seeded vanilla random, standing in for the axolotl's own random.
    fn runtime_random() -> LegacyRandom {
        LegacyRandom::from_seed(rand::random())
    }
}

impl DefaultEntityPush for AxolotlEntity {}

impl Entity for AxolotlEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(AXOLOTL_VARIANT) {
            self.set_variant(*variant);
        }
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        if !self.is_no_ai() {
            self.handle_air_supply(air_supply);
        }
    }

    fn max_air_supply(&self) -> i32 {
        AXOLOTL_TOTAL_AIR_SUPPLY
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            BABY_DIMENSIONS.scale(scale)
        } else if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_AXOLOTL_SWIM
    }

    fn swim_splash_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_AXOLOTL_SPLASH
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(VARIANT_TAG, self.variant().id());
        nbt.insert(FROM_BUCKET_TAG, self.from_bucket());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_variant(
            nbt.int_value(VARIANT_TAG)
                .map_or(AxolotlVariant::default(), AxolotlVariant::by_id),
        );
        self.set_from_bucket(
            nbt.byte_value(FROM_BUCKET_TAG)
                .is_some_and(|value| value != 0),
        );
    }
}

impl LivingEntity for AxolotlEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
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

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.should_play_dead(source, amount, &mut Self::runtime_random()) {
            self.living_base
                .brain()
                .set_memory(&memory::PLAY_DEAD_TICKS, TOTAL_PLAYDEAD_TIME);
        }
        self.default_hurt_server(world, source, amount)
    }

    fn can_be_seen_as_enemy(&self) -> bool {
        !self.is_playing_dead() && !self.is_invulnerable() && self.can_be_seen_by_anyone()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_AXOLOTL_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_AXOLOTL_DEATH)
    }

    fn travel_in_water(
        &self,
        entity: &SharedEntity,
        input: DVec3,
        _base_gravity: f64,
        _is_falling: bool,
        _old_y: f64,
    ) -> Option<MoveResult> {
        self.move_relative(self.get_speed(), input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * WATER_TRAVEL_DRAG);
        result
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for AxolotlEntity {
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

    /// Vanilla `Axolotl.getBreedOffspring`: the baby takes a parent's variant, or rarely a
    /// rare one, and never despawns.
    fn initialize_breed_offspring(&self, partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
        let offspring: &dyn Entity = offspring;
        let Some(baby) = offspring.downcast_ref::<Self>() else {
            return;
        };
        let partner: &dyn Entity = partner;
        let partner_variant = partner
            .downcast_ref::<Self>()
            .map_or(AxolotlVariant::default(), Self::variant);
        baby.set_variant(Self::breed_variant(
            self.variant(),
            partner_variant,
            &mut Self::runtime_random(),
        ));
        baby.set_persistence_required();
    }
}

impl Animal for AxolotlEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_axolotl_food(item_stack)
    }
}

impl Mob for AxolotlEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// The brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        let target = self
            .living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)?;
        let living = target.living()?;
        self.is_valid_target(living)
            .then(|| Arc::clone(target.entity()))
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        AxolotlAi::update_activity(self);
        if !self.is_no_ai() {
            let play_dead_ticks = self
                .living_base
                .brain()
                .get_memory(&memory::PLAY_DEAD_TICKS);
            self.set_playing_dead(play_dead_ticks.is_some_and(|ticks| ticks > 0));
        }
    }

    /// Vanilla `AxolotlMoveControl`: lies still while playing dead.
    fn tick_move_control(&self) {
        if !self.is_playing_dead() {
            MOVE_CONTROL.tick(self);
        }
    }

    /// Vanilla `AxolotlLookControl`: lies still while playing dead.
    fn tick_look_control(&self) {
        if !self.is_playing_dead() {
            LOOK_CONTROL.tick(self);
        }
    }

    fn max_head_x_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_in_water() {
            &sound_events::ENTITY_AXOLOTL_IDLE_WATER
        } else {
            &sound_events::ENTITY_AXOLOTL_IDLE_AIR
        })
    }

    fn play_ambient_sound(&self) {
        if !self.is_playing_dead() {
            self.make_sound(self.ambient_sound());
        }
    }

    fn play_attack_sound(&self) {
        self.play_sound(
            &sound_events::ENTITY_AXOLOTL_ATTACK,
            ATTACK_SOUND_VOLUME,
            ATTACK_SOUND_PITCH,
        );
    }

    /// Vanilla `Axolotl.checkSpawnObstruction`: water does not obstruct.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self.as_entity_event_source())
    }

    fn requires_custom_persistence(&self) -> bool {
        self.is_passenger() || self.is_leashed() || self.from_bucket()
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        !self.from_bucket() && self.custom_name().is_none()
    }

    /// Vanilla `Axolotl.usePlayerItem`: feeding a bucket of tropical fish leaves its water.
    fn use_player_item(&self, player: &Player, hand: InteractionHand) {
        let is_fish_bucket = player
            .inventory
            .lock()
            .get_item_in_hand(hand)
            .is(&vanilla_items::TROPICAL_FISH_BUCKET);
        if !is_fish_bucket {
            Mob::default_use_player_item(self, player, hand);
            return;
        }
        let overflow = player.inventory.lock().apply_filled_result(
            hand,
            ItemStack::new(&vanilla_items::WATER_BUCKET),
            player.has_infinite_materials(),
            true,
        );
        if !overflow.is_empty() {
            let _ = player.drop_item(overflow, false, Prediction::Predicted);
        }
    }

    /// Vanilla `Axolotl.finalizeSpawn`: a natural group shares two common variants and
    /// its later members are babies; a bucket keeps the variant it carried.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if spawn_reason == EntitySpawnReason::Bucket {
            return group_data;
        }
        let mut random = Self::runtime_random();
        let (group, baby) = match group_data {
            Some(SpawnGroupData::Axolotl(mut group)) => {
                let baby = group.ageable_mut().group_size() >= BABY_GROUP_SIZE;
                (group, baby)
            }
            _ => (
                AxolotlGroupData::new([
                    Self::common_spawn_variant(&mut random),
                    Self::common_spawn_variant(&mut random),
                ]),
                false,
            ),
        };
        self.set_variant(group.variant(&mut random));
        if baby {
            self.set_age(self.get_baby_start_age());
        }
        self.finalize_spawn_ageable_mob(
            level,
            difficulty,
            spawn_reason,
            Some(SpawnGroupData::Axolotl(group)),
        )
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        bucket_mob_pickup(player, hand, self)
            .unwrap_or_else(|| Animal::mob_interact_animal(self, player, hand))
    }
}

impl PathfinderMob for AxolotlEntity {
    fn get_walk_target_value_in(&self, _pos: BlockPos, _level: &dyn LevelReader) -> f32 {
        0.0
    }
}

impl Bucketable for AxolotlEntity {
    fn from_bucket(&self) -> bool {
        *self.entity_data.lock().from_bucket.get()
    }

    fn set_from_bucket(&self, from_bucket: bool) {
        self.entity_data.lock().from_bucket.set(from_bucket);
    }

    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        save_default_data_to_bucket_tag(self, bucket);
        bucket.set(AXOLOTL_VARIANT, self.variant());
        let hunting_cooldown = self
            .living_base
            .brain()
            .has_memory_value(&memory::HAS_HUNTING_COOLDOWN)
            .then(|| {
                self.living_base
                    .brain()
                    .time_until_expiry(&memory::HAS_HUNTING_COOLDOWN)
            })
            .flatten();
        update_bucket_entity_data(bucket, |tag| {
            tag.insert(AGE_TAG, self.get_age());
            tag.insert(AGE_LOCKED_TAG, self.is_age_locked());
            if let Some(cooldown) = hunting_cooldown {
                tag.insert(HUNTING_COOLDOWN_TAG, cooldown);
            }
        });
    }

    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
        self.set_age(tag.int(AGE_TAG).unwrap_or(0));
        self.set_age_locked(tag.byte(AGE_LOCKED_TAG).is_some_and(|value| value != 0));
        let brain = self.living_base.brain();
        match tag.long(HUNTING_COOLDOWN_TAG) {
            Some(cooldown) => {
                brain.set_memory_with_expiry(&memory::HAS_HUNTING_COOLDOWN, true, cooldown);
            }
            None => brain.erase_memory(&memory::HAS_HUNTING_COOLDOWN),
        }
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::AXOLOTL_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        &sound_events::ITEM_BUCKET_FILL_AXOLOTL
    }
}
