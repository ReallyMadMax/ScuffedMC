//! Vanilla `Goat`: a mountain animal that long-jumps between ledges and rams whatever it
//! sees, snapping a horn off when it rams hard rock instead.
//!
//! A rare screaming variant sounds louder, rams more often and grows the screaming
//! goat horns.

mod ai;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use ai::GoatAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::wrap_degrees;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::InstrumentComponent;
use steel_registry::data_components::vanilla_components::INSTRUMENT;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::GoatEntityData;
use steel_registry::vanilla_instrument_tags::InstrumentTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryHolder, TaggedRegistryExt as _, sound_events, vanilla_attributes,
    vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::{Random, RandomSource};
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, UuidExt as _,
};

use crate::behavior::{ITEM_BEHAVIORS, InteractionResult};
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob,
    MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, next_entity_id,
    sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::player::player_inventory::Prediction;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const IS_SCREAMING_TAG: &str = "IsScreamingGoat";
const HAS_LEFT_HORN_TAG: &str = "HasLeftHorn";
const HAS_RIGHT_HORN_TAG: &str = "HasRightHorn";
/// Vanilla `LONG_JUMPING_DIMENSION_SCALE_FACTOR`: a long-jumping goat tucks in its legs.
pub const LONG_JUMPING_DIMENSION_SCALE_FACTOR: f32 = 0.7;
/// Vanilla `Goat.BABY_SCALE`.
const BABY_SCALE: f32 = 0.55;
/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.45;
const BABY_HEIGHT: f32 = 0.65;
const BABY_EYE_HEIGHT: f32 = 0.593_75;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.531_25, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);
/// Vanilla `ADULT_ATTACK_DAMAGE` and `BABY_ATTACK_DAMAGE`.
const ADULT_ATTACK_DAMAGE: f64 = 2.0;
const BABY_ATTACK_DAMAGE: f64 = 1.0;
/// Vanilla `GOAT_FALL_DAMAGE_REDUCTION`.
pub const GOAT_FALL_DAMAGE_REDUCTION: i32 = 10;
/// Vanilla `GOAT_SCREAMING_CHANCE`.
pub const GOAT_SCREAMING_CHANCE: f64 = 0.02;
/// Vanilla `finalizeSpawn`: an adult spawns with one horn this often.
const UNIHORN_CHANCE: f32 = 0.1;
/// Vanilla `getMaxHeadYRot`, in degrees.
const MAX_HEAD_Y_ROT: f32 = 15.0;
/// Vanilla `dropHorn`: a snapped horn flies off this fast, in blocks per tick.
const HORN_DROP_MAX_HORIZONTAL_SPEED: f32 = 0.2;
const HORN_DROP_MIN_VERTICAL_SPEED: f32 = 0.3;
const HORN_DROP_MAX_VERTICAL_SPEED: f32 = 0.7;
/// Goats never path into or onto powder snow.
const POWDER_SNOW_MALUS: f32 = -1.0;
const STEP_VOLUME: f32 = 0.15;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const EAT_MIN_PITCH: f32 = 0.8;
const EAT_MAX_PITCH: f32 = 1.2;

static BRAIN_SENSORS: [SensorType<GoatEntity>; 6] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::nearest_items(),
    SensorType::nearest_adult(),
    SensorType::hurt_by(),
    SensorType::food_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<GoatEntity> =
    BrainProvider::new(&BRAIN_SENSORS, GoatAi::activities);

/// A goat.
#[entity_behavior(class = "Goat", spawn_rule)]
pub struct GoatEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<GoatEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies GoatEntity.
unsafe impl DowncastType for GoatEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/goat");
}

/// `Mth.randomBetween`: a float in `min..max`.
fn random_between(min: f32, max: f32) -> f32 {
    rand::random::<f32>() * (max - min) + min
}

impl GoatEntity {
    /// Vanilla `Goat.checkGoatSpawnRules`: on lit mountain ground.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::GOATS_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new goat.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved goat.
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
        mob_base.navigation().lock().set_can_float(true);
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::PowderSnow, POWDER_SNOW_MALUS);
            malus.set(PathType::OnTopOfPowderSnow, POWDER_SNOW_MALUS);
        }
        let mut entity_data = GoatEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let goat = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(goat.living_base.brain());
        goat
    }

    /// A runtime-seeded vanilla random, standing in for the level's random.
    fn runtime_random() -> RandomSource {
        RandomSource::Legacy(LegacyRandom::from_seed(rand::random()))
    }

    /// Whether this is the rare, louder screaming goat.
    #[must_use]
    pub fn is_screaming_goat(&self) -> bool {
        *self.entity_data.lock().is_screaming_goat.get()
    }

    /// Makes this a screaming goat or a regular one.
    pub fn set_screaming_goat(&self, screaming: bool) {
        self.entity_data.lock().is_screaming_goat.set(screaming);
    }

    /// Whether the left horn is still on.
    #[must_use]
    pub fn has_left_horn(&self) -> bool {
        *self.entity_data.lock().has_left_horn.get()
    }

    /// Whether the right horn is still on.
    #[must_use]
    pub fn has_right_horn(&self) -> bool {
        *self.entity_data.lock().has_right_horn.get()
    }

    fn set_horn(&self, left: bool, present: bool) {
        let mut entity_data = self.entity_data.lock();
        if left {
            entity_data.has_left_horn.set(present);
        } else {
            entity_data.has_right_horn.set(present);
        }
    }

    /// The sound a bucket of this goat's milk makes.
    #[must_use]
    pub fn milking_sound(&self) -> SoundEventRef {
        if self.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_MILK
        } else {
            &sound_events::ENTITY_GOAT_MILK
        }
    }

    /// The goat horn this goat grows: always the same instrument for the same goat, from
    /// the screaming horns for a screaming goat.
    #[must_use]
    pub fn create_horn(&self) -> ItemStack {
        // Vanilla `RandomSource.createThreadLocalInstance(uuid.hashCode())` draws like the
        // legacy random.
        let mut random = LegacyRandom::from_seed(i64::from(self.uuid().java_hash_code()) as u64);
        let tag = if self.is_screaming_goat() {
            InstrumentTag::SCREAMING_GOAT_HORNS
        } else {
            InstrumentTag::REGULAR_GOAT_HORNS
        };
        let instruments = REGISTRY.instruments.get_tag(&tag).unwrap_or_default();
        if instruments.is_empty() {
            return ItemStack::new(&vanilla_items::GOAT_HORN);
        }
        let index = random.next_i32_bounded(instruments.len() as i32) as usize;
        let mut horn = ItemStack::new(&vanilla_items::GOAT_HORN);
        horn.set(
            INSTRUMENT,
            InstrumentComponent::new(RegistryHolder::reference(instruments[index])),
        );
        horn
    }

    /// Snaps off a horn, flinging it as an item, and returns whether there was one.
    pub fn drop_horn(&self) -> bool {
        if AgeableMob::is_baby(self) {
            return false;
        }
        let (has_left, has_right) = (self.has_left_horn(), self.has_right_horn());
        if !has_left && !has_right {
            return false;
        }
        let drop_left = if !has_left {
            false
        } else if !has_right {
            true
        } else {
            rand::random::<bool>()
        };
        self.set_horn(drop_left, false);

        let Some(world) = self.level() else {
            return true;
        };
        let velocity = DVec3::new(
            f64::from(random_between(
                -HORN_DROP_MAX_HORIZONTAL_SPEED,
                HORN_DROP_MAX_HORIZONTAL_SPEED,
            )),
            f64::from(random_between(
                HORN_DROP_MIN_VERTICAL_SPEED,
                HORN_DROP_MAX_VERTICAL_SPEED,
            )),
            f64::from(random_between(
                -HORN_DROP_MAX_HORIZONTAL_SPEED,
                HORN_DROP_MAX_HORIZONTAL_SPEED,
            )),
        );
        let horn = ItemEntity::with_item_and_velocity(
            &vanilla_entities::ITEM,
            next_entity_id(),
            self.position(),
            self.create_horn(),
            velocity,
            Arc::downgrade(&world),
        );
        if let Err(error) = world.try_add_entity(Arc::new(horn)) {
            log::debug!("failed to add a snapped goat horn: {error}");
        }
        true
    }

    /// Vanilla `finalizeSpawn`'s goat part, drawing from `random`: cooldowns, the
    /// screaming roll and, for an adult, the chance of a missing horn.
    pub fn finalize_goat_spawn(&self, random: &mut impl Random) {
        GoatAi::init_memories(self, random);
        self.set_screaming_goat(random.next_f64() < GOAT_SCREAMING_CHANCE);
        self.age_boundary_reached();
        if !AgeableMob::is_baby(self) && random.next_f32() < UNIHORN_CHANCE {
            let left = random.next_bool();
            self.set_horn(left, false);
        }
    }

    /// Vanilla `getBreedOffspring`'s roll: a kid screams like the parent picked at random,
    /// or rarely anyway.
    pub fn baby_is_screaming(
        own_screaming: bool,
        partner_screaming: bool,
        random: &mut impl Random,
    ) -> bool {
        (if random.next_bool() {
            own_screaming
        } else {
            partner_screaming
        }) || random.next_f64() < GOAT_SCREAMING_CHANCE
    }

    /// Vanilla `ageBoundaryReached`: kids butt softer.
    fn age_boundary_reached(&self) {
        let attack_damage = if AgeableMob::is_baby(self) {
            BABY_ATTACK_DAMAGE
        } else {
            ADULT_ATTACK_DAMAGE
        };
        self.attributes()
            .lock()
            .set_base_value(vanilla_attributes::ATTACK_DAMAGE, attack_damage);
    }
}

impl DefaultEntityPush for GoatEntity {}

impl Entity for GoatEntity {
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

    fn dimensions_for_pose(&self, pose: EntityPose) -> EntityDimensions {
        let dimensions = if AgeableMob::is_baby(self) {
            BABY_DIMENSIONS
        } else {
            self.entity_type.dimensions
        };
        let dimensions = if pose == EntityPose::LongJumping {
            dimensions.scale(LONG_JUMPING_DIMENSION_SCALE_FACTOR)
        } else {
            dimensions
        };
        dimensions.scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_GOAT_STEP, STEP_VOLUME, SOUND_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(IS_SCREAMING_TAG, self.is_screaming_goat());
        nbt.insert(HAS_LEFT_HORN_TAG, self.has_left_horn());
        nbt.insert(HAS_RIGHT_HORN_TAG, self.has_right_horn());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        let flag =
            |name: &str, default: bool| nbt.byte_value(name).map_or(default, |value| value != 0);
        self.set_screaming_goat(flag(IS_SCREAMING_TAG, false));
        self.set_horn(true, flag(HAS_LEFT_HORN_TAG, true));
        self.set_horn(false, flag(HAS_RIGHT_HORN_TAG, true));
    }
}

impl LivingEntity for GoatEntity {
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

    fn get_age_scale(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            BABY_SCALE
        } else {
            1.0
        }
    }

    /// Vanilla `Goat.setYHeadRot`: the head stays within a few degrees of the body.
    fn set_y_head_rot(&self, y_head_rot: f32) {
        let max_head_y_rot = self.max_head_y_rot();
        let body = self.y_body_rot();
        let delta_from_body = wrap_degrees(y_head_rot - body);
        let delta_from_body_clamped = delta_from_body.clamp(-max_head_y_rot, max_head_y_rot);
        self.living_base
            .set_y_head_rot(body + delta_from_body_clamped);
    }

    fn calculate_fall_damage(&self, fall_distance: f64, damage_modifier: f32) -> i32 {
        self.default_calculate_fall_damage(fall_distance, damage_modifier)
            - GOAT_FALL_DAMAGE_REDUCTION
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_HURT
        } else {
            &sound_events::ENTITY_GOAT_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_DEATH
        } else {
            &sound_events::ENTITY_GOAT_DEATH
        })
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    /// Vanilla `Goat.aiStep` also eases the head down for a ram, which only the client sees.
    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for GoatEntity {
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

    fn age_boundary_changed(&self, _baby: bool) {
        self.refresh_dimensions();
        self.age_boundary_reached();
    }

    /// Vanilla `Goat.getBreedOffspring`: the kid starts with cooldowns and may scream like
    /// a parent.
    fn initialize_breed_offspring(&self, partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
        let offspring: &dyn Entity = offspring;
        let Some(kid) = offspring.downcast_ref::<Self>() else {
            return;
        };
        let mut random = Self::runtime_random();
        GoatAi::init_memories(kid, &mut random);
        let partner: &dyn Entity = partner;
        let partner_screaming = partner
            .downcast_ref::<Self>()
            .is_some_and(Self::is_screaming_goat);
        kid.set_screaming_goat(Self::baby_is_screaming(
            self.is_screaming_goat(),
            partner_screaming,
            &mut random,
        ));
    }
}

impl Animal for GoatEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::GOAT_FOOD)
    }

    fn play_eating_sound(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let sound = if self.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_EAT
        } else {
            &sound_events::ENTITY_GOAT_EAT
        };
        world.play_sound_at(
            sound,
            SoundSource::Neutral,
            self.position(),
            SOUND_VOLUME,
            random_between(EAT_MIN_PITCH, EAT_MAX_PITCH),
            None,
        );
    }
}

impl Mob for GoatEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        GoatAi::update_activity(self);
        Animal::custom_server_ai_step_animal(self);
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_Y_ROT
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_AMBIENT
        } else {
            &sound_events::ENTITY_GOAT_AMBIENT
        })
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_goat_spawn(&mut Self::runtime_random());
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `Goat.mobInteract`: a bucket milks an adult; feeding plays the eating sound
    /// a second time on top of `Animal`'s.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let held_item = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        if held_item.is(&vanilla_items::BUCKET) && !AgeableMob::is_baby(self) {
            player.play_sound(self.milking_sound(), SOUND_VOLUME, SOUND_PITCH);
            let overflow = player.inventory.lock().apply_filled_result(
                hand,
                ITEM_BEHAVIORS.default_instance(&vanilla_items::MILK_BUCKET),
                player.has_infinite_materials(),
                true,
            );
            if !overflow.is_empty() {
                let _ = player.drop_item(overflow, false, Prediction::Predicted);
            }
            return InteractionResult::Success;
        }

        let result = Animal::mob_interact_animal(self, player, hand);
        if result.consumes_action() && self.is_food(&held_item) {
            self.play_eating_sound();
        }
        result
    }
}

impl PathfinderMob for GoatEntity {}
