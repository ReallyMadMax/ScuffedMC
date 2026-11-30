//! Vanilla `Frog`: a brain-driven amphibian that eats small cube mobs with its tongue.
//!
//! Frogs are animals without a baby stage: breeding makes one parent pregnant, and it
//! lays frogspawn instead of spawning a child.

mod ai;
mod shoot_tongue;
#[cfg(test)]
mod tests;

use std::str::FromStr as _;
use std::sync::{Arc, Weak};

pub use ai::FrogAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::FROG_VARIANT;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::frog_variant::FrogVariantRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::FrogEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, RegistryExt, RegistryReference, TaggedRegistryExt, sound_events, vanilla_attributes,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::SmoothSwimmingMoveControl;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractCubeMob, AgeableMob, AgeableMobBase, Animal, AnimalBase, Entity, EntityBase,
    EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, MoverType, PathfinderMob, SharedEntity, SpawnGroupData,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// The only cube-mob size a frog can eat.
const EDIBLE_CUBE_MOB_SIZE: i32 = 1;
/// Fall damage frogs shrug off, in health points.
const FROG_FALL_DAMAGE_REDUCTION: i32 = 5;
const HEAD_ROT_SPEED: f32 = 35.0;
const MAX_HEAD_Y_ROT: f32 = 5.0;
const WATER_MALUS: f32 = 4.0;
const TRAPDOOR_MALUS: f32 = -1.0;
const WATER_TRAVEL_DRAG: f64 = 0.9;
const EAT_VOLUME: f32 = 2.0;
const EAT_PITCH: f32 = 1.0;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const DEFAULT_STEP_HEIGHT: f32 = 1.0;
const VARIANT_TAG: &str = "variant";

/// Vanilla `SmoothSwimmingMoveControl` turn limits, in degrees per tick.
const MOVE_CONTROL_MAX_TURN_X: i32 = 85;
const MOVE_CONTROL_MAX_TURN_Y: i32 = 10;
/// Speed factors of the swimming move control in and out of water.
const MOVE_CONTROL_IN_WATER_SPEED: f32 = 0.02;
const MOVE_CONTROL_OUTSIDE_WATER_SPEED: f32 = 0.1;

static MOVE_CONTROL: SmoothSwimmingMoveControl = SmoothSwimmingMoveControl::new(
    MOVE_CONTROL_MAX_TURN_X,
    MOVE_CONTROL_MAX_TURN_Y,
    MOVE_CONTROL_IN_WATER_SPEED,
    MOVE_CONTROL_OUTSIDE_WATER_SPEED,
    true,
);
static BRAIN_SENSORS: [SensorType<FrogEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::frog_attackables(),
    SensorType::frog_temptations(),
    SensorType::is_in_water(),
];
static BRAIN_PROVIDER: BrainProvider<FrogEntity> =
    BrainProvider::new(&BRAIN_SENSORS, FrogAi::activities);

/// A frog entity.
#[entity_behavior(class = "Frog", spawn_rule)]
pub struct FrogEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<FrogEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies FrogEntity.
unsafe impl DowncastType for FrogEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/frog");
}

impl FrogEntity {
    /// Vanilla `Frog.checkFrogSpawnRules`: frog-spawnable ground in enough light.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::FROGS_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new frog.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved frog.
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
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::Water, WATER_MALUS);
            malus.set(PathType::Trapdoor, TRAPDOOR_MALUS);
        }
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::Frog);
        let mut entity_data = FrogEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let frog = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(frog.living_base.brain());
        frog
    }

    /// Whether a frog's tongue can eat `entity`: frog food, and only the smallest
    /// cube mobs.
    #[must_use]
    pub fn can_eat(entity: &dyn LivingEntity) -> bool {
        if entity
            .as_cube_mob()
            .is_some_and(|cube_mob| AbstractCubeMob::size(cube_mob) != EDIBLE_CUBE_MOB_SIZE)
        {
            return false;
        }
        REGISTRY
            .entity_types
            .is_in_tag(entity.entity_type(), &EntityTypeTag::FROG_FOOD)
    }

    /// The frog's variant.
    #[must_use]
    pub fn variant(&self) -> FrogVariantRef {
        self.entity_data.lock().variant.get().value()
    }

    /// Sets the frog's variant.
    pub fn set_variant(&self, variant: FrogVariantRef) {
        self.entity_data
            .lock()
            .variant
            .set(RegistryReference::new(variant));
    }

    /// The entity the frog's tongue is reaching for.
    #[must_use]
    pub fn tongue_target(&self) -> Option<SharedEntity> {
        let id = (*self.entity_data.lock().tongue_target.get())?;
        self.level()?.get_entity_by_id(id as i32)
    }

    /// Aims the tongue at `target`.
    pub fn set_tongue_target(&self, target: &dyn Entity) {
        self.entity_data
            .lock()
            .tongue_target
            .set(Some(target.id() as u32));
    }

    /// Pulls the tongue back.
    pub fn erase_tongue_target(&self) {
        self.entity_data.lock().tongue_target.set(None);
    }

    fn has_tongue_target(&self) -> bool {
        self.entity_data.lock().tongue_target.get().is_some()
    }

    fn set_variant_by_key(&self, key: &Identifier) {
        if let Some(variant) = REGISTRY.frog_variants.by_key(key) {
            self.set_variant(variant);
        }
    }
}

impl Entity for FrogEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(FROG_VARIANT) {
            self.set_variant(variant.value());
        }
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_FROG_STEP, STEP_VOLUME, STEP_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(VARIANT_TAG, self.variant().key.to_string());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        if let Some(variant) = nbt.string(VARIANT_TAG)
            && let Ok(key) = Identifier::from_str(variant.to_str().as_ref())
        {
            self.set_variant_by_key(&key);
        }
    }
}

impl LivingEntity for FrogEntity {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_FROG_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_FROG_DEATH)
    }

    fn frog_loot_variant(&self) -> Option<&Identifier> {
        Some(&self.variant().key)
    }

    fn calculate_fall_damage(&self, fall_distance: f64, damage_modifier: f32) -> i32 {
        self.default_calculate_fall_damage(fall_distance, damage_modifier)
            - FROG_FALL_DAMAGE_REDUCTION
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

impl AgeableMob for FrogEntity {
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

    fn can_be_a_baby(&self) -> bool {
        false
    }
}

impl Animal for FrogEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        FrogAi::is_temptation(item_stack)
    }

    fn play_eating_sound(&self) {
        if let Some(world) = self.level() {
            world.play_sound_at(
                &sound_events::ENTITY_FROG_EAT,
                SoundSource::Neutral,
                self.position(),
                EAT_VOLUME,
                EAT_PITCH,
                None,
            );
        }
    }

    /// Breeding makes this frog pregnant instead of spawning a child.
    fn spawn_child_from_breeding(&self, world: &Arc<World>, partner: &dyn Animal) {
        self.finalize_spawn_child_from_breeding(world, partner, None);
        self.living_base
            .brain()
            .set_memory(&memory::IS_PREGNANT, ());
    }
}

impl Mob for FrogEntity {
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
        FrogAi::update_activity(self);
        Animal::custom_server_ai_step_animal(self);
    }

    fn tick_move_control(&self) {
        MOVE_CONTROL.tick(self);
    }

    /// The head stays pitched at the tongue target while the tongue is out.
    fn look_control_resets_x_rot(&self) -> bool {
        !self.has_tongue_target()
    }

    fn head_rot_speed(&self) -> f32 {
        HEAD_ROT_SPEED
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_Y_ROT
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_FROG_AMBIENT)
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let variant = level.biome_at(self.block_position()).and_then(|biome| {
            let mut random = LegacyRandom::from_seed(rand::random());
            REGISTRY
                .frog_variants
                .select_spawn_variant(biome, &mut random)
        });
        if let Some(variant) = variant {
            self.set_variant(variant);
        }
        FrogAi::init_memories(self);
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for FrogEntity {}
