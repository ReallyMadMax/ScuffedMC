//! Vanilla `Fox`: a crepuscular hunter of the taiga that sleeps through the day in
//! shelter, carries things in its mouth, pounces on chickens and rabbits, and trusts the
//! players it was bred by.
//!
//! VANILLA CLIENT-LOCAL: the head roll (`interestedAngle`), the eating crumbs (entity event
//! 45) and the leash offset only matter to the client.

mod goals;
mod mouth;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::FoxVariant;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::FOX_VARIANT;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::FoxEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, level_events, sound_events, vanilla_attributes,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey, UuidExt as _};
use uuid::Uuid;

use crate::behavior::InteractionResult;
use crate::entity::ai::goal::NearestAttackableTargetGoal;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ChickenEntity, ItemEntity, RabbitEntity, TurtleEntity};
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, DefaultEntityPush, Entity,
    EntityBase, EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, LivingTravelInput, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const TYPE_TAG: &str = "Type";
const TRUSTED_TAG: &str = "Trusted";
const SLEEPING_TAG: &str = "Sleeping";
const SITTING_TAG: &str = "Sitting";
const CROUCHING_TAG: &str = "Crouching";

/// Vanilla `DATA_FLAGS_ID` bits.
const FLAG_SITTING: u8 = 1;
const FLAG_CROUCHING: u8 = 4;
const FLAG_INTERESTED: u8 = 8;
const FLAG_POUNCING: u8 = 16;
const FLAG_SLEEPING: u8 = 32;
const FLAG_FACEPLANTED: u8 = 64;
const FLAG_DEFENDING: u8 = 128;

/// Vanilla `BABY_DIMENSIONS`: the fox's box scaled by `BABY_SCALE`, with its own eye
/// height and rider attachment.
const BABY_SCALE: f32 = 0.6;
const BABY_EYE_HEIGHT: f32 = 0.34375;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.375, 0.0)];

/// Vanilla `MAX_CROUCH_AMOUNT` and the step it crouches by each tick.
const MAX_CROUCH_AMOUNT: f32 = 5.0;
const CROUCH_STEP: f32 = 0.2;
/// Vanilla `aiStep`: a defending fox growls with this chance each tick.
const DEFENDING_AGGRO_CHANCE: f32 = 0.05;
/// Vanilla `tick`: a face-planted fox kicks up its block with this chance each tick.
const FACEPLANT_PARTICLE_CHANCE: f32 = 0.2;
/// Vanilla `getAmbientSound`: at night a fox alone screeches with this chance...
const SCREECH_CHANCE: f32 = 0.1;
/// ...when no player is within this many blocks...
const SCREECH_PLAYER_DISTANCE: f64 = 16.0;
/// ...this loud.
const SCREECH_VOLUME: f32 = 2.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla's constructor: foxes plan paths this long.
const REQUIRED_PATH_LENGTH: f32 = 32.0;
/// Vanilla's constructor: foxes walk past berry bushes and other damaging blocks freely.
const DAMAGING_MALUS: f32 = 0.0;

/// Vanilla `setTargetGoals` priorities: a fox's favorite prey comes first.
const FAVORITE_PREY_PRIORITY: i32 = 4;
const OTHER_PREY_PRIORITY: i32 = 6;
const LAND_PREY_INTERVAL: i32 = 10;
const FISH_PREY_INTERVAL: i32 = 20;

/// Vanilla `Fox.FoxGroupData`: a natural spawn group of foxes of one coat, its third and
/// later members kits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoxGroupData {
    /// Vanilla `super(false)`: no random baby roll.
    ageable: AgeableMobGroupData,
    variant: FoxVariant,
}

impl FoxGroupData {
    /// From this group size on, members spawn as kits.
    const KIT_GROUP_SIZE: i32 = 2;

    const fn new(variant: FoxVariant) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_should_spawn_baby(false),
            variant,
        }
    }

    /// The group's shared coat.
    #[must_use]
    pub const fn variant(&self) -> FoxVariant {
        self.variant
    }

    /// The group's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }
}

/// Fox state kept outside the synced data.
struct FoxState {
    /// Ticks since the fox last ate or picked something up.
    ticks_since_eaten: i32,
    /// How far down the fox is crouched, up to [`MAX_CROUCH_AMOUNT`].
    crouch_amount: f32,
    /// Whether the prey target goals are registered (vanilla `setTargetGoals`, whose
    /// repeat calls add the same goal instances, which the goal set keeps once).
    prey_goals: bool,
}

/// A fox.
#[entity_behavior(class = "Fox", spawn_rule)]
pub struct FoxEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<FoxEntityData>,
    state: SyncMutex<FoxState>,
}

// SAFETY: The owner-scoped type key uniquely identifies FoxEntity.
unsafe impl DowncastType for FoxEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/fox");
}

impl FoxEntity {
    /// Vanilla `Fox.checkFoxSpawnRules`: on lit grass, snow, podzol or coarse dirt.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::FOXES_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new fox.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved fox.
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
            malus.set(PathType::DamagingInNeighbor, DAMAGING_MALUS);
            malus.set(PathType::Damaging, DAMAGING_MALUS);
        }
        goals::register_goals(&mob_base);
        let mut entity_data = FoxEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let fox = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(FoxState {
                ticks_since_eaten: 0,
                crouch_amount: 0.0,
                prey_goals: false,
            }),
        };
        fox.set_can_pick_up_loot(true);
        let follow_range = fox
            .attributes()
            .lock()
            .required_value(vanilla_attributes::FOLLOW_RANGE);
        fox.mob_base
            .navigation()
            .lock()
            .set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
        fox
    }

    fn runtime_random() -> LegacyRandom {
        LegacyRandom::from_seed(rand::random())
    }

    /// The fox's coat.
    #[must_use]
    pub fn variant(&self) -> FoxVariant {
        FoxVariant::by_id(*self.entity_data.lock().variant_type.get())
    }

    /// Sets the fox's coat.
    pub fn set_variant(&self, variant: FoxVariant) {
        self.entity_data.lock().variant_type.set(variant.id());
    }

    /// The coat of a fox spawned in `biome`: snow in snowy biomes, red elsewhere.
    pub(crate) fn variant_for_biome(biome: Option<BiomeRef>) -> FoxVariant {
        if biome.is_some_and(|biome| biome.has_tag(&BiomeTag::SPAWNS_SNOW_FOXES)) {
            FoxVariant::Snow
        } else {
            FoxVariant::Red
        }
    }

    /// Vanilla `getBreedOffspring`'s coat: either parent's.
    pub(crate) fn breed_variant(
        own: FoxVariant,
        partner: FoxVariant,
        random: &mut impl Random,
    ) -> FoxVariant {
        if random.next_bool() { own } else { partner }
    }

    /// The players and mobs this fox trusts, at most two.
    #[must_use]
    pub fn trusted(&self) -> Vec<Uuid> {
        let entity_data = self.entity_data.lock();
        [
            *entity_data.trusted_id_0.get(),
            *entity_data.trusted_id_1.get(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Vanilla `addTrustedEntity`: fills the first slot, then keeps replacing the second.
    pub fn add_trusted(&self, uuid: Uuid) {
        let mut entity_data = self.entity_data.lock();
        if entity_data.trusted_id_0.get().is_some() {
            entity_data.trusted_id_1.set(Some(uuid));
        } else {
            entity_data.trusted_id_0.set(Some(uuid));
        }
    }

    fn clear_trusted(&self) {
        let mut entity_data = self.entity_data.lock();
        entity_data.trusted_id_0.set(None);
        entity_data.trusted_id_1.set(None);
    }

    /// Whether this fox trusts `entity`.
    #[must_use]
    pub fn trusts(&self, entity: &(impl Entity + ?Sized)) -> bool {
        self.trusted().contains(&entity.uuid())
    }

    fn flag(&self, flag: u8) -> bool {
        (*self.entity_data.lock().flags.get() as u8) & flag != 0
    }

    fn set_flag(&self, flag: u8, value: bool) {
        let mut entity_data = self.entity_data.lock();
        let flags = *entity_data.flags.get() as u8;
        let flags = if value { flags | flag } else { flags & !flag };
        entity_data.flags.set(flags as i8);
    }

    /// Whether the fox sits, perched or by command.
    #[must_use]
    pub fn is_sitting(&self) -> bool {
        self.flag(FLAG_SITTING)
    }

    /// Sits the fox down or stands it up.
    pub fn set_sitting(&self, sitting: bool) {
        self.set_flag(FLAG_SITTING, sitting);
    }

    /// Crouches the fox or stands it up, as when stalking.
    pub fn set_is_crouching(&self, crouching: bool) {
        self.set_flag(FLAG_CROUCHING, crouching);
    }

    /// Whether the fox watches its prey, head tilted.
    #[must_use]
    pub fn is_interested(&self) -> bool {
        self.flag(FLAG_INTERESTED)
    }

    /// Tilts the fox's head at its prey, or not.
    pub fn set_is_interested(&self, interested: bool) {
        self.set_flag(FLAG_INTERESTED, interested);
    }

    /// Whether the fox is in the air of a pounce.
    #[must_use]
    pub fn is_pouncing(&self) -> bool {
        self.flag(FLAG_POUNCING)
    }

    /// Marks the fox as pouncing, or not.
    pub fn set_is_pouncing(&self, pouncing: bool) {
        self.set_flag(FLAG_POUNCING, pouncing);
    }

    /// Puts the fox to sleep or wakes it.
    pub fn set_sleeping(&self, sleeping: bool) {
        self.set_flag(FLAG_SLEEPING, sleeping);
    }

    /// Whether the fox has its face stuck in the snow it pounced into.
    #[must_use]
    pub fn is_faceplanted(&self) -> bool {
        self.flag(FLAG_FACEPLANTED)
    }

    fn set_faceplanted(&self, faceplanted: bool) {
        self.set_flag(FLAG_FACEPLANTED, faceplanted);
    }

    /// Whether the fox fights for someone it trusts.
    pub(crate) fn is_defending(&self) -> bool {
        self.flag(FLAG_DEFENDING)
    }

    fn set_defending(&self, defending: bool) {
        self.set_flag(FLAG_DEFENDING, defending);
    }

    fn wake_up(&self) {
        self.set_sleeping(false);
    }

    /// Ends sitting, sleeping, stalking, defending and face-planting.
    fn clear_states(&self) {
        self.set_is_interested(false);
        self.set_is_crouching(false);
        self.set_sitting(false);
        self.set_sleeping(false);
        self.set_defending(false);
        self.set_faceplanted(false);
    }

    /// Whether the fox is free to walk: awake, standing and not face-planted.
    fn can_move(&self) -> bool {
        !self.is_sleeping() && !self.is_sitting() && !self.is_faceplanted()
    }

    /// Whether the fox crouched all the way down, ready to pounce.
    fn is_fully_crouched(&self) -> bool {
        self.state.lock().crouch_amount == MAX_CROUCH_AMOUNT
    }

    /// Vanilla `FoxPounceGoal.stop` straightens the fox at once.
    fn reset_crouch_amount(&self) {
        self.state.lock().crouch_amount = 0.0;
    }

    fn is_fox_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::FOX_FOOD)
    }

    /// Vanilla `STALKABLE_PREY`, also the land prey of `setTargetGoals`.
    fn is_land_prey(entity: &(impl Entity + ?Sized)) -> bool {
        entity.downcast_ref::<ChickenEntity>().is_some()
            || entity.downcast_ref::<RabbitEntity>().is_some()
    }

    /// Vanilla `setTargetGoals`: a red fox hunts chickens, rabbits and baby turtles first,
    /// a snow fox fish.
    fn set_target_goals(&self) {
        {
            let mut state = self.state.lock();
            if state.prey_goals {
                return;
            }
            state.prey_goals = true;
        }
        let (land_priority, fish_priority) = match self.variant() {
            FoxVariant::Red => (FAVORITE_PREY_PRIORITY, OTHER_PREY_PRIORITY),
            FoxVariant::Snow => (OTHER_PREY_PRIORITY, FAVORITE_PREY_PRIORITY),
        };
        let land = NearestAttackableTargetGoal::new_with_interval(
            LAND_PREY_INTERVAL,
            false,
            false,
            |target, _| Self::is_land_prey(target),
        );
        let turtle = NearestAttackableTargetGoal::new_with_interval(
            LAND_PREY_INTERVAL,
            false,
            false,
            |target, _| TurtleEntity::is_baby_on_land(target),
        );
        let fish = NearestAttackableTargetGoal::new_with_interval(
            FISH_PREY_INTERVAL,
            false,
            false,
            |target, _| target.as_schooling_fish().is_some(),
        );
        let mut target_selector = self.mob_base.target_selector().lock();
        if land_priority < fish_priority {
            target_selector.add_goal(land_priority, land);
            target_selector.add_goal(land_priority, turtle);
            target_selector.add_goal(fish_priority, fish);
        } else {
            target_selector.add_goal(fish_priority, fish);
            target_selector.add_goal(land_priority, land);
            target_selector.add_goal(land_priority, turtle);
        }
    }

    /// The end of vanilla `Fox.tick`.
    fn tick_fox_state(&self) {
        if self.is_effective_ai()
            && let Some(world) = self.level()
        {
            let in_water = self.is_in_water();
            if in_water || self.target_unchecked().is_some() || world.is_thundering() {
                self.wake_up();
            }
            if in_water || self.is_sleeping() {
                self.set_sitting(false);
            }
            if self.is_faceplanted() && rand::random::<f32>() < FACEPLANT_PARTICLE_CHANCE {
                let pos = self.block_position();
                let state = world.get_block_state(pos);
                world.level_event(
                    level_events::PARTICLES_DESTROY_BLOCK,
                    pos,
                    level_events::encode_block_state_data(u32::from(state.0)),
                    None,
                );
            }
        }
        let crouching = self.is_crouching();
        let mut state = self.state.lock();
        state.crouch_amount = if crouching {
            (state.crouch_amount + CROUCH_STEP).min(MAX_CROUCH_AMOUNT)
        } else {
            0.0
        };
    }

    /// The start of vanilla `Fox.aiStep`: eating what it holds, and standing down without
    /// a target.
    fn tick_mouth_and_stance(&self, entity: &SharedEntity) {
        if !LivingEntity::is_alive(self) || !self.is_effective_ai() {
            return;
        }
        self.tick_eating(entity);
        if self.target().is_none_or(|target| !target.is_alive()) {
            self.set_is_crouching(false);
            self.set_is_interested(false);
        }
    }

    /// Vanilla `getAmbientSound`'s night screech: no non-spectator player is near.
    fn is_alone(&self, world: &World) -> bool {
        let search_box = self.bounding_box().inflate(SCREECH_PLAYER_DISTANCE);
        !world.has_entity_in_aabb_matching(&search_box, |entity| {
            entity.as_player().is_some() && !entity.is_spectator()
        })
    }

    /// The baby box: the adult's scaled by [`BABY_SCALE`].
    fn baby_dimensions(&self) -> EntityDimensions {
        let adult = self.entity_type.dimensions.scale(BABY_SCALE);
        EntityDimensions::new_with_attachments(
            adult.width,
            adult.height,
            BABY_EYE_HEIGHT,
            EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
        )
    }

    fn save_trusted(&self, nbt: &mut NbtCompound) {
        let trusted = self
            .trusted()
            .into_iter()
            .map(|uuid| uuid.to_int_array().to_vec())
            .collect();
        nbt.insert(TRUSTED_TAG, NbtTag::List(NbtList::IntArray(trusted)));
    }

    fn load_trusted(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.clear_trusted();
        let Some(list) = nbt.list(TRUSTED_TAG) else {
            return;
        };
        let Some(arrays) = list.int_arrays() else {
            return;
        };
        for array in arrays {
            if let Some(uuid) = Uuid::from_int_array(&array.to_vec()) {
                self.add_trusted(uuid);
            }
        }
    }
}

impl DefaultEntityPush for FoxEntity {}

impl Entity for FoxEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.tick_fox_state();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            self.baby_dimensions().scale(scale)
        } else if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn is_crouching(&self) -> bool {
        self.flag(FLAG_CROUCHING)
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(FOX_VARIANT) {
            self.set_variant(*variant);
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        self.save_trusted(nbt);
        nbt.insert(SLEEPING_TAG, i8::from(self.is_sleeping()));
        nbt.insert(TYPE_TAG, self.variant().serialized_name());
        nbt.insert(SITTING_TAG, i8::from(self.is_sitting()));
        nbt.insert(CROUCHING_TAG, i8::from(self.is_crouching()));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.load_trusted(nbt);
        self.set_sleeping(nbt.byte_value(SLEEPING_TAG).is_some_and(|value| value != 0));
        self.set_variant(
            nbt.string(TYPE_TAG)
                .and_then(|name| FoxVariant::from_serialized_name(&name.to_str()))
                .unwrap_or_default(),
        );
        self.set_sitting(nbt.byte_value(SITTING_TAG).is_some_and(|value| value != 0));
        self.set_is_crouching(
            nbt.byte_value(CROUCHING_TAG)
                .is_some_and(|value| value != 0),
        );
        if self.level().is_some() {
            self.set_target_goals();
        }
    }
}

impl LivingEntity for FoxEntity {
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

    fn is_sleeping(&self) -> bool {
        self.flag(FLAG_SLEEPING)
    }

    /// Vanilla `Fox.canDispenserEquipIntoSlot`: only into its mouth.
    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::MainHand && self.can_pick_up_loot()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_FOX_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_FOX_DEATH)
    }

    /// Vanilla `Fox.dropAllDeathLoot`: the mouth item drops first, then the rest of
    /// vanilla `LivingEntity.dropAllDeathLoot`.
    fn drop_all_death_loot(&self, source: &DamageSource) {
        let mouth = self.mouth_item();
        if !mouth.is_empty() {
            let _ = self.spawn_at_location(mouth, 0.0);
            self.set_mouth_item(ItemStack::empty());
        }
        let Some(world) = self.level() else {
            return;
        };
        if self.should_drop_loot(world.as_ref()) {
            let killed_by_player = self.last_hurt_by_player_memory_time() > 0;
            self.drop_from_loot_table(source, killed_by_player);
            self.drop_custom_death_loot(source, killed_by_player);
            self.drop_custom_death_loot_mob(source, killed_by_player);
        }
        self.drop_equipment();
        self.drop_experience(&world, source.causing_entity().map(AsRef::as_ref));
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.tick_mouth_and_stance(entity);
        if self.is_sleeping() || self.is_immobile() {
            self.set_jumping(false);
            let input = self.travel_input();
            self.set_travel_input(LivingTravelInput::new(0.0, input.vertical(), 0.0));
        }
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        if self.is_defending() && rand::random::<f32>() < DEFENDING_AGGRO_CHANCE {
            self.play_sound(&sound_events::ENTITY_FOX_AGGRO, SOUND_VOLUME, SOUND_PITCH);
        }
        result
    }
}

impl AgeableMob for FoxEntity {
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

    fn get_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        let offspring = self.create_breed_offspring(world)?;
        let Some(kit) = offspring.downcast_ref::<Self>() else {
            log::error!("fox breeding created a {}", offspring.entity_type().key);
            return None;
        };
        let partner_variant = partner
            .downcast_ref::<Self>()
            .map_or(FoxVariant::Red, Self::variant);
        kit.set_variant(Self::breed_variant(
            self.variant(),
            partner_variant,
            &mut Self::runtime_random(),
        ));
        Some(offspring)
    }
}

impl Animal for FoxEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_fox_food(item_stack)
    }

    fn play_eating_sound(&self) {
        self.play_sound(&sound_events::ENTITY_FOX_EAT, SOUND_VOLUME, SOUND_PITCH);
    }
}

impl Mob for FoxEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `Fox.setTarget`: dropping its target ends a fox's defense.
    fn set_target(&self, target: Option<&SharedEntity>) -> bool {
        if self.is_defending() && target.is_none() {
            self.set_defending(false);
        }
        self.mob_base()
            .set_target(target, |target| self.is_valid_target(target))
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    /// Vanilla `FoxMoveControl`: a fox that sleeps, sits or is face-planted stays put.
    fn tick_move_control(&self) {
        if self.can_move() {
            self.mob_tick_move_control();
        }
    }

    /// Vanilla `FoxLookControl`: a sleeping fox does not look around...
    fn tick_look_control(&self) {
        if !self.is_sleeping() {
            self.mob_tick_look_control();
        }
    }

    /// ...and keeps its pitch while pouncing, crouching, watching prey or face-planted.
    fn look_control_resets_x_rot(&self) -> bool {
        !self.is_pouncing()
            && !self.is_crouching()
            && !self.is_interested()
            && !self.is_faceplanted()
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        if self.is_sleeping() {
            return Some(&sound_events::ENTITY_FOX_SLEEP);
        }
        if let Some(world) = self.level()
            && !world.is_bright_outside()
            && rand::random::<f32>() < SCREECH_CHANCE
            && self.is_alone(&world)
        {
            return Some(&sound_events::ENTITY_FOX_SCREECH);
        }
        Some(&sound_events::ENTITY_FOX_AMBIENT)
    }

    fn play_ambient_sound(&self) {
        let sound = self.ambient_sound();
        if sound == Some(&sound_events::ENTITY_FOX_SCREECH) {
            self.play_sound(
                &sound_events::ENTITY_FOX_SCREECH,
                SCREECH_VOLUME,
                self.voice_pitch(),
            );
        } else {
            self.make_sound(sound);
        }
    }

    fn can_hold_item(&self, item_stack: &ItemStack) -> bool {
        self.can_hold_in_mouth(item_stack)
    }

    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        self.pick_up_in_mouth(world, item_entity);
    }

    /// Vanilla `onOffspringSpawnedFromEgg`: a kit from a spawn egg trusts its user.
    fn on_offspring_spawned_from_egg(&self, spawner: &Player, offspring: &SharedEntity) {
        if let Some(kit) = offspring.downcast_ref::<Self>() {
            kit.add_trusted(spawner.uuid());
        }
    }

    /// Vanilla `Fox.finalizeSpawn`: a group shares its first member's coat for the biome,
    /// its third and later members are kits, and some foxes carry something.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let biome_variant = Self::variant_for_biome(level.biome_at(self.block_position()));
        let (group, kit) = match group_data {
            Some(SpawnGroupData::Fox(mut group)) => {
                let kit = group.ageable_mut().group_size() >= FoxGroupData::KIT_GROUP_SIZE;
                (group, kit)
            }
            _ => (FoxGroupData::new(biome_variant), false),
        };
        self.set_variant(group.variant());
        if kit {
            self.set_age(self.get_baby_start_age());
        }
        if level.is_server_level() {
            self.set_target_goals();
        }
        if let Some(item) = Self::spawn_mouth_item(&mut Self::runtime_random()) {
            self.set_mouth_item(item);
        }
        self.finalize_spawn_ageable_mob(
            level,
            difficulty,
            spawn_reason,
            Some(SpawnGroupData::Fox(group)),
        )
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for FoxEntity {}
