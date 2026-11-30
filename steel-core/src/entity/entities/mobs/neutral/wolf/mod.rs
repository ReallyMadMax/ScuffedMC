//! Vanilla `Wolf`: a neutral wild canine that hunts small animals, and once tamed with
//! bones sits, follows and fights for its owner, wears a dyeable collar and wolf armor.
//!
//! VANILLA CLIENT-LOCAL: the head tilt and tail angle, the shaking splash particles and the
//! leash offset only matter to the client.

mod armor;
mod goals;
#[cfg(test)]
mod tests;

pub(crate) use goals::WolfAvoidEntityGoal;

use std::str::FromStr as _;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::{
    DYE, WOLF_COLLAR, WOLF_SOUND_VARIANT, WOLF_VARIANT,
};
use steel_registry::dye_color::DyeColor;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::WolfEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::wolf_sound_variant::{WolfAge, WolfSoundVariantRef};
use steel_registry::wolf_variant::WolfVariantRef;
use steel_registry::{
    REGISTRY, RegistryExt as _, RegistryReference, TaggedRegistryExt as _, sound_events,
    vanilla_attributes, vanilla_entities, vanilla_game_events, vanilla_items,
    vanilla_wolf_sound_variants,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, Identifier,
    TICKS_PER_SECOND,
};
use uuid::Uuid;

use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{
    BegGoal, BreedGoal, FloatGoal, FollowOwnerGoal, HurtByTargetGoal, LeapAtTargetGoal,
    LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, NonTameRandomTargetGoal,
    OwnerHurtByTargetGoal, OwnerHurtTargetGoal, RandomLookAroundGoal,
    ResetUniversalAngerTargetGoal, SitWhenOrderedToGoal, TamableAnimalPanicGoal,
    WaterAvoidingRandomStrollGoal,
};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::TurtleEntity;
use crate::entity::{
    AbstractHorse, AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase,
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityReference, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, NeutralMob, OwnableEntity,
    PathfinderMob, PersistentAnger, SharedEntity, SpawnGroupData, SpawnRule, TamableAnimal,
    TamableAnimalBase, runtime_random, sync_dirty_mob_effects,
};
use crate::inventory::container::Container as _;
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const TAG_COLLAR_COLOR: &str = "CollarColor";
const TAG_VARIANT: &str = "variant";
const TAG_SOUND_VARIANT: &str = "sound_variant";

/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.3;
const BABY_HEIGHT: f32 = 0.425;
const BABY_EYE_HEIGHT: f32 = 0.343_75;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.4375, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);
/// Vanilla `START_HEALTH` and `TAME_HEALTH`.
const START_HEALTH: f64 = 8.0;
const TAME_HEALTH: f64 = 40.0;
/// Vanilla `DEFAULT_COLLAR_COLOR`.
const DEFAULT_COLLAR_COLOR: DyeColor = DyeColor::Red;
/// Vanilla `tryToTame`: one bone in this many tames a wolf.
const TAMING_CHANCE: i32 = 3;
/// Vanilla `mobInteract`'s `feed(player, hand, itemStack, 2.0F, 2.0F)`.
const FEED_HEALING_FACTOR: f32 = 2.0;
const FEED_DEFAULT_HEAL: f32 = 2.0;
/// Vanilla `PERSISTENT_ANGER_TIME`, `TimeUtil.rangeOfSeconds(20, 39)`: how long a wolf
/// stays angry, in seconds, both ends included.
const PERSISTENT_ANGER_SECONDS_MIN: i64 = 20;
const PERSISTENT_ANGER_SECONDS_MAX: i64 = 39;
/// Vanilla `getMaxSpawnClusterSize`.
const MAX_SPAWN_CLUSTER_SIZE: i32 = 8;
/// Vanilla `getMaxHeadXRot` while sitting, and `Mob`'s otherwise.
const SITTING_MAX_HEAD_X_ROT: f32 = 20.0;
const STANDING_MAX_HEAD_X_ROT: f32 = 40.0;
/// Vanilla `getAmbientSound`: one ambient sound in this many pants or whines...
const PANT_CHANCE: i32 = 3;
/// ...and a tamed wolf below this health whines.
const WHINE_HEALTH: f32 = 20.0;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// Vanilla `getSoundVolume`.
const SOUND_VOLUME: f32 = 0.4;
/// Vanilla `tick`'s shake: each tick advances the shake this far...
const SHAKE_ANIM_STEP: f32 = 0.05;
/// ...until it is this far along.
const SHAKE_ANIM_END: f32 = 2.0;
/// Vanilla `tick`'s shake sound pitch spread.
const SHAKE_PITCH_SPREAD: f32 = 0.2;

/// Vanilla `Wolf.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 1;
const PANIC_PRIORITY: i32 = 1;
const PANIC_SPEED: f64 = 1.5;
const SIT_PRIORITY: i32 = 2;
const AVOID_LLAMA_PRIORITY: i32 = 3;
const LEAP_PRIORITY: i32 = 4;
const LEAP_HEIGHT: f32 = 0.4;
const MELEE_PRIORITY: i32 = 5;
const MELEE_SPEED: f64 = 1.0;
const FOLLOW_OWNER_PRIORITY: i32 = 6;
const FOLLOW_OWNER_SPEED: f64 = 1.0;
const FOLLOW_OWNER_START_DISTANCE: f32 = 10.0;
const FOLLOW_OWNER_STOP_DISTANCE: f32 = 2.0;
const BREED_PRIORITY: i32 = 7;
const BREED_SPEED: f64 = 1.0;
const STROLL_PRIORITY: i32 = 8;
const STROLL_SPEED: f64 = 1.0;
const BEG_PRIORITY: i32 = 9;
const BEG_LOOK_DISTANCE: f64 = 8.0;
const LOOK_PRIORITY: i32 = 10;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const OWNER_HURT_BY_PRIORITY: i32 = 1;
const OWNER_HURT_PRIORITY: i32 = 2;
const HURT_BY_PRIORITY: i32 = 3;
const ANGER_TARGET_PRIORITY: i32 = 4;
const ANGER_TARGET_INTERVAL: i32 = 10;
const PREY_PRIORITY: i32 = 5;
const TURTLE_PRIORITY: i32 = 6;
const SKELETON_PRIORITY: i32 = 7;
const RESET_ANGER_PRIORITY: i32 = 8;

/// Vanilla `DamageTypeTags.PANIC_ENVIRONMENTAL_CAUSES`: wolves only panic at the
/// environment.
static PANIC_ENVIRONMENTAL_CAUSES: Identifier = DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES;

/// Vanilla `Wolf.WolfPackData`: a natural spawn group of wolves sharing one coat.
#[derive(Debug, Clone, Copy)]
pub struct WolfPackData {
    /// Vanilla `super(false)`: no pups.
    ageable: AgeableMobGroupData,
    variant: WolfVariantRef,
}

impl WolfPackData {
    const fn new(variant: WolfVariantRef) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_should_spawn_baby(false),
            variant,
        }
    }

    /// The pack's shared coat.
    #[must_use]
    pub const fn variant(&self) -> WolfVariantRef {
        self.variant
    }

    /// The pack's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }
}

impl PartialEq for WolfPackData {
    fn eq(&self, other: &Self) -> bool {
        self.ageable == other.ageable && self.variant.key == other.variant.key
    }
}

/// Wolf state kept outside the synced data.
struct WolfState {
    /// Vanilla `isWet`: soaked by water or rain, until shaken dry.
    is_wet: bool,
    /// Vanilla `isShaking`.
    is_shaking: bool,
    /// Vanilla `shakeAnim` and `shakeAnimO`: how far the shake has gone.
    shake_anim: f32,
    shake_anim_o: f32,
}

impl WolfState {
    /// Vanilla `cancelShake`, which also ends being wet once a shake finishes.
    const fn stop_shaking(&mut self) {
        self.is_shaking = false;
        self.shake_anim = 0.0;
        self.shake_anim_o = 0.0;
    }
}

/// A wolf.
#[entity_behavior(class = "Wolf", spawn_rule)]
pub struct WolfEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    tamable_base: TamableAnimalBase,
    entity_data: SyncMutex<WolfEntityData>,
    persistent_anger: SyncMutex<PersistentAnger>,
    state: SyncMutex<WolfState>,
}

// SAFETY: The owner-scoped type key uniquely identifies WolfEntity.
unsafe impl DowncastType for WolfEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/wolf");
}

impl WolfEntity {
    /// Vanilla `Wolf.checkWolfSpawnRules`: wolf ground, in the light.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::WOLVES_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new wolf.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved wolf.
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
            malus.set(PathType::PowderSnow, -1.0);
            malus.set(PathType::OnTopOfPowderSnow, -1.0);
        }
        Self::register_goals(&mob_base);
        let mut entity_data = WolfEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        entity_data.collar_color.set(DEFAULT_COLLAR_COLOR.id());
        if let Some(classic) = REGISTRY
            .wolf_sound_variants
            .by_key(&vanilla_wolf_sound_variants::CLASSIC.key)
        {
            entity_data
                .sound_variant
                .set(RegistryReference::new(classic));
        }
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            tamable_base: TamableAnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            persistent_anger: SyncMutex::new(PersistentAnger::new()),
            state: SyncMutex::new(WolfState {
                is_wet: false,
                is_shaking: false,
                shake_anim: 0.0,
                shake_anim_o: 0.0,
            }),
        }
    }

    fn register_goals(mob_base: &MobBase) {
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
            goal_selector.add_goal(
                PANIC_PRIORITY,
                TamableAnimalPanicGoal::with_panic_causes(PANIC_SPEED, |_| {
                    &PANIC_ENVIRONMENTAL_CAUSES
                }),
            );
            goal_selector.add_goal(SIT_PRIORITY, SitWhenOrderedToGoal::new());
            goal_selector.add_goal(AVOID_LLAMA_PRIORITY, WolfAvoidEntityGoal::llamas());
            goal_selector.add_goal(LEAP_PRIORITY, LeapAtTargetGoal::new(LEAP_HEIGHT));
            goal_selector.add_goal(MELEE_PRIORITY, MeleeAttackGoal::new(MELEE_SPEED, true));
            goal_selector.add_goal(
                FOLLOW_OWNER_PRIORITY,
                FollowOwnerGoal::new(
                    FOLLOW_OWNER_SPEED,
                    FOLLOW_OWNER_START_DISTANCE,
                    FOLLOW_OWNER_STOP_DISTANCE,
                ),
            );
            goal_selector.add_goal(BREED_PRIORITY, BreedGoal::new(BREED_SPEED));
            goal_selector.add_goal(
                STROLL_PRIORITY,
                WaterAvoidingRandomStrollGoal::new(STROLL_SPEED),
            );
            goal_selector.add_goal(BEG_PRIORITY, BegGoal::new(BEG_LOOK_DISTANCE));
            goal_selector.add_goal(
                LOOK_PRIORITY,
                LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
            );
            goal_selector.add_goal(LOOK_PRIORITY, RandomLookAroundGoal::new());
        }
        let mut target_selector = mob_base.target_selector().lock();
        target_selector.add_goal(OWNER_HURT_BY_PRIORITY, OwnerHurtByTargetGoal::new());
        target_selector.add_goal(OWNER_HURT_PRIORITY, OwnerHurtTargetGoal::new());
        target_selector.add_goal(
            HURT_BY_PRIORITY,
            HurtByTargetGoal::new().set_alert_others([]),
        );
        target_selector.add_goal(
            ANGER_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                ANGER_TARGET_INTERVAL,
                true,
                false,
                |target, world, wolf| {
                    wolf.and_then(Entity::as_neutral_mob)
                        .is_some_and(|wolf| wolf.is_angry_at(target, world))
                },
            ),
        );
        target_selector.add_goal(
            PREY_PRIORITY,
            NonTameRandomTargetGoal::new(false, |target, _| Self::is_prey(target)),
        );
        target_selector.add_goal(
            TURTLE_PRIORITY,
            NonTameRandomTargetGoal::new(false, |target, _| TurtleEntity::is_baby_on_land(target)),
        );
        target_selector.add_goal(
            SKELETON_PRIORITY,
            NearestAttackableTargetGoal::new(false, |target, _| {
                target.as_abstract_skeleton().is_some()
            }),
        );
        target_selector.add_goal(
            RESET_ANGER_PRIORITY,
            ResetUniversalAngerTargetGoal::new(true),
        );
    }

    /// Vanilla `PREY_SELECTOR`: the animals an untamed wolf hunts.
    fn is_prey(target: &dyn LivingEntity) -> bool {
        let entity_type = target.entity_type();
        target.as_animal().is_some()
            && (entity_type == &vanilla_entities::SHEEP
                || entity_type == &vanilla_entities::RABBIT
                || entity_type == &vanilla_entities::FOX)
    }

    /// The wolf's coat.
    #[must_use]
    pub fn variant(&self) -> WolfVariantRef {
        self.entity_data.lock().variant.get().value()
    }

    /// Sets the wolf's coat.
    pub fn set_variant(&self, variant: WolfVariantRef) {
        self.entity_data
            .lock()
            .variant
            .set(RegistryReference::new(variant));
    }

    /// The wolf's voice.
    #[must_use]
    pub fn sound_variant(&self) -> WolfSoundVariantRef {
        self.entity_data.lock().sound_variant.get().value()
    }

    /// Sets the wolf's voice.
    pub fn set_sound_variant(&self, sound_variant: WolfSoundVariantRef) {
        self.entity_data
            .lock()
            .sound_variant
            .set(RegistryReference::new(sound_variant));
    }

    /// Vanilla `getSoundSet`: a pup's voice or a grown wolf's.
    fn sound_set(&self) -> &'static WolfAge {
        let sound_variant = self.sound_variant();
        if AgeableMob::is_baby(self) {
            &sound_variant.baby_sounds
        } else {
            &sound_variant.adult_sounds
        }
    }

    /// Vanilla `WolfSoundVariants.pickRandomSoundVariant`.
    fn pick_random_sound_variant(&self, random: &mut RandomSource) {
        if let Some(sound_variant) = REGISTRY.wolf_sound_variants.pick_random(random) {
            self.set_sound_variant(sound_variant);
        }
    }

    /// The color of the wolf's collar.
    #[must_use]
    pub fn collar_color(&self) -> DyeColor {
        DyeColor::by_id(*self.entity_data.lock().collar_color.get())
    }

    /// Dyes the wolf's collar.
    pub fn set_collar_color(&self, color: DyeColor) {
        self.entity_data.lock().collar_color.set(color.id());
    }

    /// Whether the wolf tilts its head at a player holding something it wants.
    #[must_use]
    pub fn is_interested(&self) -> bool {
        *self.entity_data.lock().interested.get()
    }

    /// Vanilla `setIsInterested`.
    pub fn set_is_interested(&self, interested: bool) {
        self.entity_data.lock().interested.set(interested);
    }

    /// Vanilla `isFood`: the `wolf_food` tag.
    #[must_use]
    pub fn is_wolf_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::WOLF_FOOD)
    }

    /// Whether the wolf is soaked and has yet to shake itself dry.
    #[must_use]
    pub fn is_wet(&self) -> bool {
        self.state.lock().is_wet
    }

    /// Whether the wolf is shaking itself dry.
    #[must_use]
    pub fn is_shaking(&self) -> bool {
        self.state.lock().is_shaking
    }

    /// Vanilla `tryToTame`: one bone in [`TAMING_CHANCE`] tames the wolf, which then stops,
    /// forgets its target and sits; returns whether it was tamed.
    pub(crate) fn try_to_tame(&self, player: &Player, random: &mut RandomSource) -> bool {
        let tamed = self.tame_with_chance(player, TAMING_CHANCE, random);
        if tamed {
            self.mob_base.navigation().lock().stop();
            let _ = self.set_target(None);
            self.set_ordered_to_sit(true);
        }
        self.broadcast_taming_result(tamed);
        tamed
    }

    /// Vanilla `getBreedOffspring` for an already created `pup`: a parent's coat, and of
    /// tame parents their owner and a collar mixing both colors; then a random voice.
    pub(crate) fn initialize_offspring(
        &self,
        partner: &Self,
        pup: &Self,
        random: &mut RandomSource,
    ) {
        pup.set_variant(if random.next_bool() {
            self.variant()
        } else {
            partner.variant()
        });
        if self.is_tame() {
            pup.set_owner_reference(self.owner_reference());
            pup.set_tame(true, true);
            pup.set_collar_color(DyeColor::get_mixed_color(
                self.collar_color(),
                partner.collar_color(),
            ));
        }
        pup.pick_random_sound_variant(random);
    }

    /// Vanilla `mobInteract` for a tamed wolf.
    fn tame_interact(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> Option<InteractionResult> {
        if self.is_food(item_stack) && self.get_health() < self.get_max_health() {
            self.feed(
                player,
                hand,
                item_stack,
                FEED_HEALING_FACTOR,
                FEED_DEFAULT_HEAL,
            );
            return Some(InteractionResult::Success);
        }

        let collar_dye = REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::WOLF_COLLAR_DYES);
        if collar_dye && self.is_owned_by(player) {
            if let Some(color) = item_stack.get(DYE).copied()
                && color != self.collar_color()
            {
                self.set_collar_color(color);
                consume_held_item(player, hand);
                return Some(InteractionResult::Success);
            }
            return None;
        }

        if let Some(result) = self.interact_with_armor(player, hand, item_stack) {
            return Some(result);
        }

        let result = Animal::mob_interact_animal(self, player, hand);
        if !result.consumes_action() && self.is_owned_by(player) {
            self.set_ordered_to_sit(!self.is_ordered_to_sit());
            self.set_jumping(false);
            self.mob_base.navigation().lock().stop();
            let _ = self.set_target(None);
            return Some(InteractionResult::SuccessWithoutItem);
        }
        Some(result)
    }

    /// Vanilla `aiStep`'s server part: a wet wolf standing still on the ground starts to
    /// shake, and the anger timer runs.
    fn ai_step_shake_and_anger(&self) {
        let start_shaking = {
            let mut state = self.state.lock();
            let start =
                state.is_wet && !state.is_shaking && !self.is_path_finding() && self.on_ground();
            if start {
                state.is_shaking = true;
                state.shake_anim = 0.0;
                state.shake_anim_o = 0.0;
            }
            start
        };
        if start_shaking {
            self.broadcast_entity_event(EntityStatus::ShakeWetness);
        }
        if let Some(world) = self.level() {
            self.update_persistent_anger(&world, true);
        }
    }

    /// The end of vanilla `Wolf.tick`: water and rain soak the wolf and stop a shake; a
    /// shake shakes it dry.
    fn tick_wetness(&self) {
        if !LivingEntity::is_alive(self) {
            return;
        }
        if self.is_in_water_or_rain() {
            let cancelled = {
                let mut state = self.state.lock();
                state.is_wet = true;
                let was_shaking = state.is_shaking;
                if was_shaking {
                    state.stop_shaking();
                }
                was_shaking
            };
            if cancelled {
                self.broadcast_entity_event(EntityStatus::CancelShakeWetness);
            }
            return;
        }

        let started = {
            let mut state = self.state.lock();
            if !state.is_shaking {
                return;
            }
            let started = state.shake_anim == 0.0;
            state.shake_anim_o = state.shake_anim;
            state.shake_anim += SHAKE_ANIM_STEP;
            if state.shake_anim_o >= SHAKE_ANIM_END {
                state.is_wet = false;
                state.stop_shaking();
            }
            started
        };
        if started {
            let pitch = (rand::random::<f32>() - rand::random::<f32>()) * SHAKE_PITCH_SPREAD + 1.0;
            self.play_sound(&sound_events::ENTITY_WOLF_SHAKE, SOUND_VOLUME, pitch);
            self.game_event(&vanilla_game_events::ENTITY_ACTION);
        }
        // VANILLA CLIENT-LOCAL: the splash particles past the start of the shake.
    }

    fn set_variant_by_key(&self, key: &Identifier) {
        if let Some(variant) = REGISTRY.wolf_variants.by_key(key) {
            self.set_variant(variant);
        }
    }

    fn set_sound_variant_by_key(&self, key: &Identifier) {
        if let Some(sound_variant) = REGISTRY.wolf_sound_variants.by_key(key) {
            self.set_sound_variant(sound_variant);
        }
    }

    fn read_key(nbt: BorrowedNbtCompoundView<'_, '_>, tag: &str) -> Option<Identifier> {
        nbt.string(tag)
            .and_then(|value| Identifier::from_str(value.to_str().as_ref()).ok())
    }
}

/// Vanilla `ItemStack.consume(1, player)`: one of the held item, unless the player has
/// infinite materials.
fn consume_held_item(player: &Player, hand: InteractionHand) {
    let has_infinite_materials = player.has_infinite_materials();
    let mut inventory = player.inventory.lock();
    inventory
        .get_item_in_hand_mut(hand)
        .consume(1, has_infinite_materials);
    inventory.set_changed();
}

impl DefaultEntityPush for WolfEntity {}

impl Entity for WolfEntity {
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
        self.tick_wetness();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(WOLF_VARIANT) {
            self.set_variant(variant.value());
        }
        if let Some(sound_variant) = item_stack.get(WOLF_SOUND_VARIANT) {
            self.set_sound_variant(sound_variant.value());
        }
        if let Some(color) = item_stack.get(WOLF_COLLAR) {
            self.set_collar_color(*color);
        }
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

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            self.sound_set().step_sound,
            STEP_SOUND_VOLUME,
            STEP_SOUND_PITCH,
        );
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
        self.save_tamable_animal(nbt);
        nbt.insert(TAG_COLLAR_COLOR, self.collar_color().id() as i8);
        nbt.insert(TAG_VARIANT, self.variant().key.to_string());
        self.add_persistent_anger_save_data(nbt);
        nbt.insert(TAG_SOUND_VARIANT, self.sound_variant().key.to_string());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.load_tamable_animal(nbt);
        if let Some(variant) = Self::read_key(nbt, TAG_VARIANT) {
            self.set_variant_by_key(&variant);
        }
        self.set_collar_color(
            nbt.get(TAG_COLLAR_COLOR)
                .and_then(|tag| tag.codec_i8())
                .map_or(DEFAULT_COLLAR_COLOR, |id| DyeColor::by_id(i32::from(id))),
        );
        self.read_persistent_anger_save_data(nbt);
        if let Some(sound_variant) = Self::read_key(nbt, TAG_SOUND_VARIANT) {
            self.set_sound_variant_by_key(&sound_variant);
        }
    }
}

impl LivingEntity for WolfEntity {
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

    fn sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    fn hurt_sound(&self, source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.can_armor_absorb(source) {
            &sound_events::ITEM_WOLF_ARMOR_DAMAGE
        } else {
            self.sound_set().hurt_sound
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(self.sound_set().death_sound)
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source) {
            return false;
        }
        self.set_ordered_to_sit(false);
        self.default_hurt_server(world, source, amount)
    }

    fn actually_hurt(&self, world: &World, source: &DamageSource, amount: f32) {
        if self.can_armor_absorb(source) {
            self.absorb_with_armor(world, amount);
        } else {
            self.default_actually_hurt(world, source, amount);
        }
    }

    fn hurt_armor(&self, source: &DamageSource, damage: f32) {
        self.do_hurt_equipment(source, damage, &[EquipmentSlot::Body]);
    }

    fn die(&self, source: &DamageSource) {
        {
            let mut state = self.state.lock();
            state.is_wet = false;
            state.stop_shaking();
        }
        self.tamable_die(source);
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.ai_step_shake_and_anger();
        result
    }
}

impl AgeableMob for WolfEntity {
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

    fn initialize_breed_offspring(&self, partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
        let (Some(partner), Some(pup)) = (
            partner.downcast_ref::<Self>(),
            offspring.downcast_ref::<Self>(),
        ) else {
            return;
        };
        self.initialize_offspring(partner, pup, &mut runtime_random());
    }
}

impl Animal for WolfEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_wolf_food(item_stack)
    }

    /// Vanilla `Wolf.canMate`: two tame wolves in love, the partner not sitting.
    fn can_mate(&self, partner: &dyn Animal) -> bool {
        if partner.uuid() == self.uuid() || !self.is_tame() {
            return false;
        }
        let Some(partner) = partner.downcast_ref::<Self>() else {
            return false;
        };
        partner.is_tame()
            && !partner.is_in_sitting_pose()
            && self.is_in_love()
            && partner.is_in_love()
    }
}

impl Mob for WolfEntity {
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

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        self.tamable_can_attack(target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        let sound_set = self.sound_set();
        Some(if self.is_angry() {
            sound_set.growl_sound
        } else if rand::random_range(0..PANT_CHANCE) == 0 {
            if self.is_tame() && self.get_health() < WHINE_HEALTH {
                sound_set.whine_sound
            } else {
                sound_set.pant_sound
            }
        } else {
            sound_set.ambient_sound
        })
    }

    fn max_head_x_rot(&self) -> f32 {
        if self.is_in_sitting_pose() {
            SITTING_MAX_HEAD_X_ROT
        } else {
            STANDING_MAX_HEAD_X_ROT
        }
    }

    fn max_spawn_cluster_size(&self) -> i32 {
        MAX_SPAWN_CLUSTER_SIZE
    }

    fn mob_can_be_leashed(&self) -> bool {
        !self.is_angry()
    }

    fn can_shear_equipment(&self, player: &Player) -> bool {
        self.is_owned_by(player)
    }

    /// Vanilla `Wolf.finalizeSpawn`: a pack member takes the pack's coat; a first wolf picks
    /// its biome's and starts a pack with it. Each wolf gets a random voice.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut random = RandomSource::Legacy(LegacyRandom::from_seed(rand::random()));
        let group_data = if let Some(SpawnGroupData::Wolf(pack)) = group_data {
            self.set_variant(pack.variant());
            group_data
        } else {
            let selected = level.biome_at(self.block_position()).and_then(|biome| {
                REGISTRY
                    .wolf_variants
                    .select_spawn_variant(biome, &mut random)
            });
            if let Some(variant) = selected {
                self.set_variant(variant);
                Some(SpawnGroupData::Wolf(WolfPackData::new(variant)))
            } else {
                group_data
            }
        };
        self.pick_random_sound_variant(&mut random);
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        if self.is_tame() {
            if let Some(result) = self.tame_interact(player, hand, &item_stack) {
                return result;
            }
        } else if item_stack.is(&vanilla_items::BONE) && !self.is_angry() {
            consume_held_item(player, hand);
            let _ = self.try_to_tame(player, &mut runtime_random());
            return InteractionResult::SuccessServer;
        }
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for WolfEntity {}

impl OwnableEntity for WolfEntity {
    fn owner_reference(&self) -> Option<EntityReference> {
        self.tamable_base.owner_reference()
    }
}

impl TamableAnimal for WolfEntity {
    fn tamable_base(&self) -> &TamableAnimalBase {
        &self.tamable_base
    }

    fn tamable_flags(&self) -> i8 {
        *self.entity_data.lock().tamable_animal().flags.get()
    }

    fn set_tamable_flags(&self, flags: i8) {
        self.entity_data
            .lock()
            .tamable_animal_mut()
            .flags
            .set(flags);
    }

    fn set_synced_owner(&self, owner: Option<Uuid>) {
        self.entity_data
            .lock()
            .tamable_animal_mut()
            .owneruuid
            .set(owner);
    }

    /// Vanilla `Wolf.applyTamingSideEffects`: a tamed wolf grows to full tame health.
    fn apply_taming_side_effects(&self) {
        if self.is_tame() {
            self.attributes()
                .lock()
                .set_base_value(vanilla_attributes::MAX_HEALTH, TAME_HEALTH);
            self.set_health(TAME_HEALTH as f32);
        } else {
            self.attributes()
                .lock()
                .set_base_value(vanilla_attributes::MAX_HEALTH, START_HEALTH);
        }
    }

    /// Vanilla `Wolf.wantsToAttack`: never creepers, ghasts or armor stands, its owner's tamed
    /// animals and wolves, or a player its owner may not harm.
    fn wants_to_attack(&self, target: &dyn LivingEntity, owner: &dyn LivingEntity) -> bool {
        let target_type = target.entity_type();
        if target_type == &vanilla_entities::CREEPER
            || target_type == &vanilla_entities::GHAST
            || target_type == &vanilla_entities::ARMOR_STAND
        {
            return false;
        }
        if let Some(wolf) = target.downcast_ref::<Self>() {
            return !wolf.is_tame()
                || wolf
                    .owner()
                    .is_none_or(|wolf_owner| wolf_owner.id() != owner.id());
        }
        if let (Some(target), Some(owner)) = (target.as_player(), owner.as_player())
            && !owner.can_harm_player(target)
        {
            return false;
        }
        if target
            .as_abstract_horse()
            .is_some_and(AbstractHorse::is_tamed)
        {
            return false;
        }
        !target
            .as_tamable_animal()
            .is_some_and(TamableAnimal::is_tame)
    }
}

impl NeutralMob for WolfEntity {
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger> {
        &self.persistent_anger
    }

    fn persistent_anger_end_time(&self) -> i64 {
        *self.entity_data.lock().anger_end_time.get()
    }

    fn set_persistent_anger_end_time(&self, end_time: i64) {
        self.entity_data.lock().anger_end_time.set(end_time);
    }

    fn start_persistent_anger_timer(&self) {
        let ticks_per_second = i64::from(TICKS_PER_SECOND);
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_SECONDS_MIN * ticks_per_second
                ..=PERSISTENT_ANGER_SECONDS_MAX * ticks_per_second,
        ));
    }
}
