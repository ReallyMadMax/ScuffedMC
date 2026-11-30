//! Vanilla `TropicalFish`: schooling fish in patterns and colors.

mod variant;

pub use variant::TropicalFishVariant;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::{
    TROPICAL_FISH_BASE_COLOR, TROPICAL_FISH_PATTERN, TROPICAL_FISH_PATTERN_COLOR,
};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_entity_data::TropicalFishEntityData;
use steel_registry::{sound_events, vanilla_blocks, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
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
    PathfinderMob, SchoolSpawnGroupData, SchoolingFishBase, SharedEntity, SpawnGroupData,
    SpawnRule, WATER_ANIMAL_AMBIENT_SOUND_INTERVAL, WaterAnimal, bucket_mob_pickup,
    check_surface_water_spawn, load_default_data_from_bucket_tag, save_default_data_to_bucket_tag,
    sync_dirty_mob_effects, water_creature_experience_reward,
};
use crate::fluid::get_fluid_state_from_block;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const VARIANT_TAG: &str = "Variant";

/// Vanilla `TropicalFish.TropicalFishGroupData`: a school whose fish share one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TropicalFishGroupData {
    school: SchoolSpawnGroupData,
    variant: TropicalFishVariant,
}

impl TropicalFishGroupData {
    /// The school's leader.
    #[must_use]
    pub const fn school(self) -> SchoolSpawnGroupData {
        self.school
    }

    /// The variant every fish of the group spawns as.
    #[must_use]
    pub const fn variant(self) -> TropicalFishVariant {
        self.variant
    }
}

/// A tropical fish.
#[entity_behavior(class = "TropicalFish", spawn_rule)]
pub struct TropicalFishEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    schooling_base: SchoolingFishBase,
    entity_data: SyncMutex<TropicalFishEntityData>,
    /// Vanilla `isSchool`: lone fish end their spawn group.
    is_school: SyncMutex<bool>,
}

// SAFETY: The owner-scoped type key uniquely identifies TropicalFishEntity.
unsafe impl DowncastType for TropicalFishEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/tropical_fish");
}

impl TropicalFishEntity {
    /// Vanilla `SpawnPlacements` predicate: `TropicalFish.checkTropicalFishSpawnRules`, water
    /// near the surface, or at any height in biomes that allow it.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        get_fluid_state_from_block(level.get_block_state(pos.below())).is_water()
            && level.get_block_state(pos.above()).get_block() == &vanilla_blocks::WATER
            && (level.biome_at(pos).is_some_and(|biome| {
                biome.has_tag(&BiomeTag::ALLOWS_TROPICAL_FISH_SPAWNS_AT_ANY_HEIGHT)
            }) || check_surface_water_spawn(level, pos))
    };

    /// The fish's pattern and colors.
    #[must_use]
    pub fn variant(&self) -> TropicalFishVariant {
        TropicalFishVariant::from_packed_id(self.packed_variant())
    }

    /// Vanilla `getPackedVariant`, the synced variant.
    #[must_use]
    pub fn packed_variant(&self) -> i32 {
        *self.entity_data.lock().id_type_variant.get()
    }

    /// Restyles the fish.
    pub fn set_variant(&self, variant: TropicalFishVariant) {
        self.entity_data
            .lock()
            .id_type_variant
            .set(variant.packed_id());
    }

    /// Creates a new tropical fish.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved tropical fish.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (living_base, mob_base) = new_fish_living_and_mob_base(entity_type);
        <Self as AbstractFish>::register_fish_goals(&mob_base);
        SchoolingFishBase::register_goals(&mob_base);
        let mut entity_data = TropicalFishEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            schooling_base: SchoolingFishBase::new(),
            entity_data: SyncMutex::new(entity_data),
            is_school: SyncMutex::new(true),
        }
    }
}

impl Entity for TropicalFishEntity {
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

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(pattern) = item_stack.get(TROPICAL_FISH_PATTERN) {
            self.set_variant(self.variant().with_pattern(*pattern));
        }
        if let Some(base_color) = item_stack.get(TROPICAL_FISH_BASE_COLOR) {
            self.set_variant(self.variant().with_base_color(*base_color));
        }
        if let Some(pattern_color) = item_stack.get(TROPICAL_FISH_PATTERN_COLOR) {
            self.set_variant(self.variant().with_pattern_color(*pattern_color));
        }
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_FISH_SWIM
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_fish(nbt);
        nbt.insert(VARIANT_TAG, self.variant().packed_id());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_fish(nbt);
        let variant = nbt.int_value(VARIANT_TAG).map_or(
            TropicalFishVariant::DEFAULT,
            TropicalFishVariant::from_packed_id,
        );
        self.set_variant(variant);
    }
}

impl LivingEntity for TropicalFishEntity {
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
        Some(&sound_events::ENTITY_TROPICAL_FISH_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_TROPICAL_FISH_DEATH)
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

impl Mob for TropicalFishEntity {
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
        Some(&sound_events::ENTITY_TROPICAL_FISH_AMBIENT)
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

    fn is_max_group_size_reached(&self, _group_size: i32) -> bool {
        !*self.is_school.lock()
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
        let mut group_data =
            self.finalize_spawn_schooling_fish(level, difficulty, spawn_reason, group_data);
        let variant = if let Some(SpawnGroupData::TropicalFish(tropical_fish)) = group_data {
            tropical_fish.variant()
        } else {
            // Vanilla draws from the level's random, which Steel seeds per use from runtime
            // randomness.
            let mut random = LegacyRandom::from_seed(rand::random());
            let (variant, schools) = TropicalFishVariant::roll_spawn_variant(&mut random);
            if schools {
                group_data = Some(SpawnGroupData::TropicalFish(TropicalFishGroupData {
                    school: SchoolSpawnGroupData::new(self.uuid()),
                    variant,
                }));
            } else {
                *self.is_school.lock() = false;
            }
            variant
        };
        self.set_variant(variant);
        group_data
    }
}

impl PathfinderMob for TropicalFishEntity {}

impl WaterAnimal for TropicalFishEntity {}

impl Bucketable for TropicalFishEntity {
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
        let variant = self.variant();
        bucket.set(TROPICAL_FISH_PATTERN, variant.pattern);
        bucket.set(TROPICAL_FISH_BASE_COLOR, variant.base_color);
        bucket.set(TROPICAL_FISH_PATTERN_COLOR, variant.pattern_color);
    }

    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::TROPICAL_FISH_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        FISH_PICKUP_SOUND
    }
}

impl AbstractFish for TropicalFishEntity {
    fn flop_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_TROPICAL_FISH_FLOP
    }

    /// Vanilla `AbstractSchoolingFish.canRandomSwim`: followers swim after their leader.
    fn can_random_swim(&self) -> bool {
        !self.is_follower()
    }
}

impl AbstractSchoolingFish for TropicalFishEntity {
    fn schooling_base(&self) -> &SchoolingFishBase {
        &self.schooling_base
    }
}
