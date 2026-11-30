//! Vanilla `Salmon`: a schooling fish in three sizes.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::SALMON_SIZE;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::entity_variant::SalmonVariant;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SalmonEntityData;
use steel_registry::{sound_events, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::weighted_random::get_random_item;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use super::{FISH_PICKUP_SOUND, new_fish_living_and_mob_base};
use crate::behavior::InteractionResult;
use crate::entity::EntityEventSource as _;
use crate::entity::ai::control::FishMoveControl;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractFish, AbstractSchoolingFish, Bucketable, Entity, EntityBase, EntityBaseLoad,
    EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase,
    PathfinderMob, SchoolingFishBase, SharedEntity, SpawnGroupData, SpawnRule,
    WATER_ANIMAL_AMBIENT_SOUND_INTERVAL, WaterAnimal, bucket_mob_pickup, check_surface_water_spawn,
    load_default_data_from_bucket_tag, save_default_data_to_bucket_tag, sync_dirty_mob_effects,
    water_creature_experience_reward,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `Salmon.getMaxSchoolSize`.
const SALMON_MAX_SCHOOL_SIZE: i32 = 5;
const TYPE_TAG: &str = "type";
/// Vanilla `Salmon.finalizeSpawn`: spawn sizes and their weights.
const SPAWN_VARIANT_WEIGHTS: [(SalmonVariant, i32); 3] = [
    (SalmonVariant::Small, 30),
    (SalmonVariant::Medium, 50),
    (SalmonVariant::Large, 15),
];

/// A salmon.
#[entity_behavior(class = "Salmon", spawn_rule)]
pub struct SalmonEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    schooling_base: SchoolingFishBase,
    entity_data: SyncMutex<SalmonEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SalmonEntity.
unsafe impl DowncastType for SalmonEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/salmon");
}

impl SalmonEntity {
    /// Vanilla `SpawnPlacements` predicate: `WaterAnimal.checkSurfaceWaterAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule =
        |_entity_type, level, _spawn_reason, pos, _random| check_surface_water_spawn(level, pos);

    /// Creates a new salmon.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved salmon.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    /// Vanilla `Salmon.finalizeSpawn`'s weighted size roll.
    pub(crate) fn random_spawn_variant(random: &mut impl Random) -> SalmonVariant {
        get_random_item(random, &SPAWN_VARIANT_WEIGHTS, |(_, weight)| *weight)
            .map_or_else(SalmonVariant::default, |(variant, _)| *variant)
    }

    /// The salmon's size.
    #[must_use]
    pub fn variant(&self) -> SalmonVariant {
        SalmonVariant::by_id(*self.entity_data.lock().variant_type.get())
    }

    /// Resizes the salmon, refreshing its dimensions when the size changes.
    pub fn set_variant(&self, variant: SalmonVariant) {
        let changed = {
            let mut entity_data = self.entity_data.lock();
            let changed = *entity_data.variant_type.get() != variant.id();
            entity_data.variant_type.set(variant.id());
            changed
        };
        if changed {
            // Vanilla `onSyncedDataUpdated(DATA_TYPE)`.
            self.refresh_dimensions();
        }
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (living_base, mob_base) = new_fish_living_and_mob_base(entity_type);
        <Self as AbstractFish>::register_fish_goals(&mob_base);
        SchoolingFishBase::register_goals(&mob_base);
        let mut entity_data = SalmonEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let salmon = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            schooling_base: SchoolingFishBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        salmon.refresh_dimensions();
        salmon
    }
}

impl Entity for SalmonEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.tick_schooling();
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        self.handle_water_animal_air_supply(air_supply);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    /// Vanilla `Salmon.getDefaultDimensions`: the type's size scaled by the salmon's.
    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = self.entity_type.dimensions;
        if self.entity_type.fixed {
            return dimensions;
        }
        dimensions
            .scale(self.variant().bounding_box_scale())
            .scale(LivingEntity::get_scale(self))
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(SALMON_SIZE) {
            self.set_variant(*variant);
        }
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_FISH_SWIM
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_fish(nbt);
        nbt.insert(TYPE_TAG, self.variant().serialized_name());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_fish(nbt);
        let variant = nbt
            .string(TYPE_TAG)
            .and_then(|name| SalmonVariant::from_serialized_name(&name.to_str()))
            .unwrap_or_default();
        self.set_variant(variant);
    }
}

impl LivingEntity for SalmonEntity {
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
        Some(&sound_events::ENTITY_SALMON_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SALMON_DEATH)
    }

    fn base_experience_reward(&self) -> i32 {
        water_creature_experience_reward()
    }

    fn travel_in_water(
        &self,
        entity: &SharedEntity,
        input: DVec3,
        _base_gravity: f64,
        _is_falling: bool,
        _old_y: f64,
    ) -> Option<MoveResult> {
        self.fish_travel_in_water(entity, input)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.flop_on_land();
        Mob::mob_ai_step(self, entity)
    }
}

impl Mob for SalmonEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn tick_move_control(&self) {
        FishMoveControl::tick(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SALMON_AMBIENT)
    }

    fn ambient_sound_interval(&self) -> i32 {
        WATER_ANIMAL_AMBIENT_SOUND_INTERVAL
    }

    /// Vanilla `WaterAnimal.checkSpawnObstruction`: only entities obstruct, not liquids.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self.as_entity_event_source())
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    fn requires_custom_persistence(&self) -> bool {
        self.fish_requires_custom_persistence()
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        self.fish_remove_when_far_away()
    }

    fn max_spawn_cluster_size(&self) -> i32 {
        self.max_school_size()
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        bucket_mob_pickup(player, hand, self).unwrap_or(InteractionResult::Pass)
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut random = LegacyRandom::from_seed(rand::random());
        self.set_variant(Self::random_spawn_variant(&mut random));
        self.finalize_spawn_schooling_fish(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for SalmonEntity {}

impl WaterAnimal for SalmonEntity {}

impl Bucketable for SalmonEntity {
    fn from_bucket(&self) -> bool {
        *self.entity_data.lock().abstract_fish.from_bucket.get()
    }

    fn set_from_bucket(&self, from_bucket: bool) {
        self.entity_data
            .lock()
            .abstract_fish
            .from_bucket
            .set(from_bucket);
    }

    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        save_default_data_to_bucket_tag(self, bucket);
        bucket.set(SALMON_SIZE, self.variant());
    }

    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::SALMON_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        FISH_PICKUP_SOUND
    }
}

impl AbstractFish for SalmonEntity {
    fn flop_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_SALMON_FLOP
    }

    /// Vanilla `AbstractSchoolingFish.canRandomSwim`: followers swim after their leader.
    fn can_random_swim(&self) -> bool {
        !self.is_follower()
    }
}

impl AbstractSchoolingFish for SalmonEntity {
    fn schooling_base(&self) -> &SchoolingFishBase {
        &self.schooling_base
    }

    fn max_school_size(&self) -> i32 {
        SALMON_MAX_SCHOOL_SIZE
    }
}
