//! Vanilla `Cat`: a village and swamp-hut feline that is tamed with raw fish, sits on
//! chests, furnaces and beds, sleeps on its sleeping owner and brings morning gifts.
//!
//! VANILLA CLIENT-LOCAL: the lying-down and relaxing animation amounts, whether it lies on a
//! sleeping player, the taming hearts and smoke, and the leash offset only matter to the
//! client.

mod goals;
#[cfg(test)]
mod tests;

use std::str::FromStr as _;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_protocol::packets::game::SoundSource;
use steel_registry::cat_sound_variant::{CatAge, CatSoundVariantRef};
use steel_registry::cat_variant::{CatVariantRef, SpawnCondition};
use steel_registry::data_components::vanilla_components::{
    CAT_COLLAR, CAT_SOUND_VARIANT, CAT_VARIANT, DYE,
};
use steel_registry::dye_color::DyeColor;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::CatEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryExt as _, RegistryReference, TaggedRegistryExt as _, sound_events,
    vanilla_cat_sound_variants, vanilla_entities,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Downcast as _, DowncastType, DowncastTypeKey, Identifier, WorldAabb};
use uuid::Uuid;

use crate::behavior::InteractionResult;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::goal::{
    BreedGoal, CatLieOnBlockGoal, CatSitOnBlockGoal, FloatGoal, FollowOwnerGoal, GoalId,
    LeapAtTargetGoal, LookAtPlayerGoal, NonTameRandomTargetGoal, OcelotAttackGoal,
    SitWhenOrderedToGoal, TamableAnimalPanicGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ItemEntity, TurtleEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntityReference, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, OwnableEntity, PathfinderMob, SharedEntity, SpawnGroupData,
    SpawnRule, TamableAnimal, TamableAnimalBase, next_entity_id, runtime_random,
    sync_dirty_mob_effects,
};
use crate::inventory::container::Container as _;
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
use goals::{
    AVOID_SPRINT_SPEED, CatAvoidEntityGoal, CatRelaxOnOwnerGoal, CatTemptGoal, TEMPT_SPEED,
};

const TAG_COLLAR_COLOR: &str = "CollarColor";
const TAG_VARIANT: &str = "variant";
const TAG_SOUND_VARIANT: &str = "sound_variant";

/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.3;
const BABY_HEIGHT: f32 = 0.35;
const BABY_EYE_HEIGHT: f32 = 0.343_75;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.3125, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);
/// Vanilla `DEFAULT_COLLAR_COLOR`.
const DEFAULT_COLLAR_COLOR: DyeColor = DyeColor::Red;
/// Vanilla `tryToTame`: one fish in this many tames a cat.
const TAMING_CHANCE: i32 = 3;
/// Vanilla `mobInteract`'s `feed(player, hand, itemStack, 1.0F, 1.0F)`.
const FEED_HEALING_FACTOR: f32 = 1.0;
const FEED_DEFAULT_HEAL: f32 = 1.0;
/// Vanilla `removeWhenFarAway`: a stray older than this many ticks may despawn.
const DESPAWN_AGE: i32 = 2400;
/// Vanilla `getAmbientSoundInterval`.
const AMBIENT_SOUND_INTERVAL: i32 = 120;
/// Vanilla `getAmbientSound`: a tamed cat purreows one ambient sound in this many.
const PURREOW_CHANCE: i32 = 4;
/// Vanilla `tick`: a tempted stray begs this often, in ticks...
const BEG_INTERVAL: i32 = 100;
/// ...and a lying or relaxing cat purrs this often.
const PURR_INTERVAL: i32 = 5;
/// Vanilla `handleLieDown`'s purr volume: this, spread by up to this either way.
const PURR_VOLUME: f32 = 0.6;
const PURR_VOLUME_SPREAD: f32 = 0.4;
const SOUND_PITCH: f32 = 1.0;
const EAT_SOUND_VOLUME: f32 = 1.0;
const BEG_SOUND_VOLUME: f32 = 1.0;
/// Vanilla `giveMorningGift`: the cat first hops up to this many blocks sideways...
const GIFT_TELEPORT_HORIZONTAL: i32 = 5;
/// ...and this many up or down.
const GIFT_TELEPORT_VERTICAL: i32 = 2;

/// Vanilla `Cat.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 1;
const PANIC_PRIORITY: i32 = 1;
const PANIC_SPEED: f64 = 1.5;
const SIT_PRIORITY: i32 = 2;
const RELAX_ON_OWNER_PRIORITY: i32 = 3;
const TEMPT_PRIORITY: i32 = 4;
const AVOID_PLAYERS_PRIORITY: i32 = 4;
const LIE_ON_BLOCK_PRIORITY: i32 = 5;
const LIE_ON_BLOCK_SPEED: f64 = 1.1;
const LIE_ON_BLOCK_RANGE: i32 = 8;
const FOLLOW_OWNER_PRIORITY: i32 = 6;
const FOLLOW_OWNER_SPEED: f64 = 1.0;
const FOLLOW_OWNER_START_DISTANCE: f32 = 10.0;
const FOLLOW_OWNER_STOP_DISTANCE: f32 = 5.0;
const SIT_ON_BLOCK_PRIORITY: i32 = 7;
const SIT_ON_BLOCK_SPEED: f64 = 0.8;
const LEAP_PRIORITY: i32 = 8;
const LEAP_HEIGHT: f32 = 0.3;
const ATTACK_PRIORITY: i32 = 9;
const BREED_PRIORITY: i32 = 10;
const BREED_SPEED: f64 = 0.8;
const STROLL_PRIORITY: i32 = 11;
const STROLL_SPEED: f64 = 0.8;
/// Vanilla's `1.0000001E-5F`: cats almost always stroll on land.
const STROLL_WATER_PROBABILITY: f32 = 1.000_000_1e-5;
const LOOK_AT_PLAYER_PRIORITY: i32 = 12;
const LOOK_AT_PLAYER_DISTANCE: f64 = 10.0;
const PREY_PRIORITY: i32 = 1;

/// Cat state kept outside the synced data.
struct CatState {
    /// Whether the tempt goal runs (vanilla `temptGoal.isRunning()`).
    tempted: bool,
    /// Whether the tempting player is the one the cat took to (vanilla
    /// `CatTemptGoal.selectedPlayer.equals(player)`), which it does not shy from.
    tempter_selected: bool,
    /// Vanilla `avoidPlayersGoal`, registered while the cat is stray.
    avoid_players_goal: Option<GoalId>,
}

/// A cat.
#[entity_behavior(class = "Cat", spawn_rule)]
pub struct CatEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    tamable_base: TamableAnimalBase,
    entity_data: SyncMutex<CatEntityData>,
    state: SyncMutex<CatState>,
}

// SAFETY: The owner-scoped type key uniquely identifies CatEntity.
unsafe impl DowncastType for CatEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/cat");
}

impl CatEntity {
    /// Vanilla `Cat.hiss`: a phantom sees it and turns away.
    pub fn hiss(&self) {
        self.make_sound(Some(&sound_events::ENTITY_CAT_HISS));
    }

    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new cat.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved cat.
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
        Self::register_goals(&mob_base);
        let mut entity_data = CatEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        entity_data.collar_color.set(DEFAULT_COLLAR_COLOR.id());
        if let Some(classic) = REGISTRY
            .cat_sound_variants
            .by_key(&vanilla_cat_sound_variants::CLASSIC.key)
        {
            entity_data
                .sound_variant
                .set(RegistryReference::new(classic));
        }
        let cat = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            tamable_base: TamableAnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(CatState {
                tempted: false,
                tempter_selected: false,
                avoid_players_goal: None,
            }),
        };
        cat.reassess_tame_goals();
        cat
    }

    fn register_goals(mob_base: &MobBase) {
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
            goal_selector.add_goal(PANIC_PRIORITY, TamableAnimalPanicGoal::new(PANIC_SPEED));
            goal_selector.add_goal(SIT_PRIORITY, SitWhenOrderedToGoal::new());
            goal_selector.add_goal(RELAX_ON_OWNER_PRIORITY, CatRelaxOnOwnerGoal::new());
            goal_selector.add_goal(TEMPT_PRIORITY, CatTemptGoal::new());
            goal_selector.add_goal(
                LIE_ON_BLOCK_PRIORITY,
                CatLieOnBlockGoal::new(LIE_ON_BLOCK_SPEED, LIE_ON_BLOCK_RANGE),
            );
            goal_selector.add_goal(
                FOLLOW_OWNER_PRIORITY,
                FollowOwnerGoal::new(
                    FOLLOW_OWNER_SPEED,
                    FOLLOW_OWNER_START_DISTANCE,
                    FOLLOW_OWNER_STOP_DISTANCE,
                ),
            );
            goal_selector.add_goal(
                SIT_ON_BLOCK_PRIORITY,
                CatSitOnBlockGoal::new(SIT_ON_BLOCK_SPEED),
            );
            goal_selector.add_goal(LEAP_PRIORITY, LeapAtTargetGoal::new(LEAP_HEIGHT));
            goal_selector.add_goal(ATTACK_PRIORITY, OcelotAttackGoal::new());
            goal_selector.add_goal(BREED_PRIORITY, BreedGoal::new(BREED_SPEED));
            goal_selector.add_goal(
                STROLL_PRIORITY,
                WaterAvoidingRandomStrollGoal::with_probability(
                    STROLL_SPEED,
                    STROLL_WATER_PROBABILITY,
                ),
            );
            goal_selector.add_goal(
                LOOK_AT_PLAYER_PRIORITY,
                LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
            );
        }
        let mut target_selector = mob_base.target_selector().lock();
        target_selector.add_goal(
            PREY_PRIORITY,
            NonTameRandomTargetGoal::new(false, |target, _| {
                target.entity_type() == &vanilla_entities::RABBIT
            }),
        );
        target_selector.add_goal(
            PREY_PRIORITY,
            NonTameRandomTargetGoal::new(false, |target, _| TurtleEntity::is_baby_on_land(target)),
        );
    }

    /// Vanilla `reassessTameGoals`: a stray avoids players; the goal is re-registered, last,
    /// whenever the cat is tamed or untamed.
    fn reassess_tame_goals(&self) {
        let mut goal_selector = self.mob_base.goal_selector().lock();
        let mut state = self.state.lock();
        if let Some(goal) = state.avoid_players_goal.take() {
            goal_selector.remove_goal(self, goal);
        }
        if !self.is_tame() {
            state.avoid_players_goal =
                Some(goal_selector.add_goal(AVOID_PLAYERS_PRIORITY, CatAvoidEntityGoal::players()));
        }
    }

    /// The cat's coat.
    #[must_use]
    pub fn variant(&self) -> CatVariantRef {
        self.entity_data.lock().variant.get().value()
    }

    /// Sets the cat's coat.
    pub fn set_variant(&self, variant: CatVariantRef) {
        self.entity_data
            .lock()
            .variant
            .set(RegistryReference::new(variant));
    }

    /// The cat's voice.
    #[must_use]
    pub fn sound_variant(&self) -> CatSoundVariantRef {
        self.entity_data.lock().sound_variant.get().value()
    }

    /// Sets the cat's voice.
    pub fn set_sound_variant(&self, sound_variant: CatSoundVariantRef) {
        self.entity_data
            .lock()
            .sound_variant
            .set(RegistryReference::new(sound_variant));
    }

    /// Vanilla `getSoundSet`: a kitten's voice or a grown cat's.
    fn sound_set(&self) -> &'static CatAge {
        let sound_variant = self.sound_variant();
        if AgeableMob::is_baby(self) {
            &sound_variant.baby_sounds
        } else {
            &sound_variant.adult_sounds
        }
    }

    /// The color of the cat's collar.
    #[must_use]
    pub fn collar_color(&self) -> DyeColor {
        DyeColor::by_id(*self.entity_data.lock().collar_color.get())
    }

    /// Dyes the cat's collar.
    pub fn set_collar_color(&self, color: DyeColor) {
        self.entity_data.lock().collar_color.set(color.id());
    }

    /// Whether the cat lies down, on a bed or its owner.
    #[must_use]
    pub fn is_lying(&self) -> bool {
        *self.entity_data.lock().is_lying.get()
    }

    /// Lies the cat down, or gets it up.
    pub fn set_lying(&self, lying: bool) {
        self.entity_data.lock().is_lying.set(lying);
    }

    /// Whether the cat settles in beside its sleeping owner (vanilla `RELAX_STATE_ONE`).
    #[must_use]
    pub fn is_relax_state_one(&self) -> bool {
        *self.entity_data.lock().relax_state_one.get()
    }

    /// Vanilla `setRelaxStateOne`.
    pub fn set_relax_state_one(&self, relaxing: bool) {
        self.entity_data.lock().relax_state_one.set(relaxing);
    }

    /// Whether raw fish tempt this cat right now.
    #[must_use]
    pub fn is_tempted(&self) -> bool {
        self.state.lock().tempted
    }

    fn set_tempted(&self, tempted: bool) {
        self.state.lock().tempted = tempted;
    }

    fn is_tempter_selected(&self) -> bool {
        self.state.lock().tempter_selected
    }

    fn set_tempter_selected(&self, selected: bool) {
        self.state.lock().tempter_selected = selected;
    }

    /// Vanilla `isFood`: the `cat_food` tag.
    #[must_use]
    pub fn is_cat_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::CAT_FOOD)
    }

    /// Vanilla `tryToTame`: one fish in [`TAMING_CHANCE`] tames the cat, which then sits;
    /// returns whether it was tamed.
    pub(crate) fn try_to_tame(&self, player: &Player, random: &mut RandomSource) -> bool {
        let tamed = self.tame_with_chance(player, TAMING_CHANCE, random);
        if tamed {
            self.set_ordered_to_sit(true);
        }
        self.broadcast_taming_result(tamed);
        tamed
    }

    /// Vanilla `getBreedOffspring` for an already created `kitten`: a parent's coat, and of
    /// tame parents their owner and a collar mixing both colors.
    pub(crate) fn initialize_offspring(
        &self,
        partner: &Self,
        kitten: &Self,
        random: &mut RandomSource,
    ) {
        kitten.set_variant(if random.next_bool() {
            self.variant()
        } else {
            partner.variant()
        });
        if self.is_tame() {
            kitten.set_owner_reference(self.owner_reference());
            kitten.set_tame(true, true);
            kitten.set_collar_color(DyeColor::get_mixed_color(
                self.collar_color(),
                partner.collar_color(),
            ));
        }
    }

    /// Vanilla `VariantUtils.selectVariantToSpawn` for a cat spawning at `pos`: the
    /// `SpawnContext` checks of each coat's spawn conditions.
    pub(crate) fn select_variant(
        level: &dyn ServerLevelAccessor,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> Option<CatVariantRef> {
        let world = level.get_level();
        let biome = level.biome_at(pos);
        REGISTRY.cat_variants.select_spawn_variant(
            |condition| match condition {
                SpawnCondition::Structure { structures } => Self::parse_tag(structures)
                    .is_some_and(|tag| world.has_structure_with_piece_at(pos, &tag)),
                SpawnCondition::MoonBrightness { min, max } => {
                    let brightness = world.moon_brightness();
                    min.is_none_or(|min| brightness >= min)
                        && max.is_none_or(|max| brightness <= max)
                }
                SpawnCondition::Biome { biomes } => biome.is_some_and(|biome| {
                    Self::parse_tag(biomes).map_or_else(
                        || Identifier::from_str(biomes).is_ok_and(|key| biome.key == key),
                        |tag| REGISTRY.biomes.is_in_tag(biome, &tag),
                    )
                }),
            },
            random,
        )
    }

    /// A `#namespace:path` tag reference, as registry data writes it.
    fn parse_tag(reference: &str) -> Option<Identifier> {
        Identifier::from_str(reference.strip_prefix('#')?).ok()
    }

    /// Vanilla `CatRelaxOnOwnerGoal.giveMorningGift`: the cat hops somewhere near, then
    /// drops a gift from `cat_morning_gift` in front of it.
    pub(crate) fn give_morning_gift(&self, random: &mut RandomSource) {
        let Some(world) = self.level() else {
            return;
        };
        let around = self
            .leash_holder()
            .map_or_else(|| self.block_position(), |holder| holder.block_position());
        let horizontal = GIFT_TELEPORT_HORIZONTAL * 2 + 1;
        let vertical = GIFT_TELEPORT_VERTICAL * 2 + 1;
        let x = around.x() + random.next_i32_bounded(horizontal) - GIFT_TELEPORT_HORIZONTAL;
        let y = around.y() + random.next_i32_bounded(vertical) - GIFT_TELEPORT_VERTICAL;
        let z = around.z() + random.next_i32_bounded(horizontal) - GIFT_TELEPORT_HORIZONTAL;
        let _ = self.random_teleport(
            &world,
            f64::from(x),
            f64::from(y),
            f64::from(z),
            false,
            Some(&BlockTag::CAT_DOES_NOT_TELEPORT_TO),
        );
        let cat_pos = self.block_position();
        let body_yaw = self.y_body_rot().to_radians();
        let drop_at = DVec3::new(
            f64::from(cat_pos.x()) - f64::from(trig::sin(body_yaw)),
            f64::from(cat_pos.y()),
            f64::from(cat_pos.z()) + f64::from(trig::cos(body_yaw)),
        );
        self.drop_from_gift_loot_table(
            &vanilla_loot_tables::GAMEPLAY_CAT_MORNING_GIFT,
            &mut |world, item_stack| {
                let item = ItemEntity::with_item(
                    &vanilla_entities::ITEM,
                    next_entity_id(),
                    drop_at,
                    item_stack,
                    Arc::downgrade(world),
                );
                if let Err(error) = world.try_add_entity(Arc::new(item)) {
                    log::debug!("failed to add a cat's morning gift: {error}");
                }
            },
        );
    }

    /// Vanilla `mobInteract` for the owner of a tamed cat.
    fn owner_interact(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> InteractionResult {
        if REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::CAT_COLLAR_DYES)
        {
            if let Some(color) = item_stack.get(DYE).copied()
                && color != self.collar_color()
            {
                self.set_collar_color(color);
                consume_held_item(player, hand);
                self.set_persistence_required();
                return InteractionResult::Success;
            }
        } else if self.is_food(item_stack) && self.get_health() < self.get_max_health() {
            self.feed(
                player,
                hand,
                item_stack,
                FEED_HEALING_FACTOR,
                FEED_DEFAULT_HEAL,
            );
            return InteractionResult::Success;
        }

        let result = Animal::mob_interact_animal(self, player, hand);
        if result.consumes_action() {
            return result;
        }
        self.set_ordered_to_sit(!self.is_ordered_to_sit());
        InteractionResult::Success
    }

    /// The end of vanilla `Cat.tick`: a tempted stray begs, and a lying or relaxing cat
    /// purrs.
    fn tick_sounds(&self) {
        let tick_count = self.tick_count();
        if self.is_tempted() && !self.is_tame() && tick_count % BEG_INTERVAL == 0 {
            self.play_sound(
                self.sound_set().beg_for_food_sound,
                BEG_SOUND_VOLUME,
                SOUND_PITCH,
            );
        }
        if (self.is_lying() || self.is_relax_state_one()) && tick_count % PURR_INTERVAL == 0 {
            let volume =
                PURR_VOLUME + PURR_VOLUME_SPREAD * (rand::random::<f32>() - rand::random::<f32>());
            self.play_sound(self.sound_set().purr_sound, volume, SOUND_PITCH);
        }
    }

    /// Vanilla `Cat.customServerAiStep`: a cat crouches while it creeps and sprints when it
    /// dashes.
    fn update_gait(&self) {
        let move_control = self.mob_base.controls().lock().move_control;
        let speed = (move_control.operation() == MoveControlOperation::MoveTo)
            .then(|| move_control.speed_modifier());
        let (pose, sprinting) = match speed {
            Some(speed) if speed == TEMPT_SPEED => (EntityPose::Sneaking, false),
            Some(speed) if speed == AVOID_SPRINT_SPEED => (EntityPose::Standing, true),
            _ => (EntityPose::Standing, false),
        };
        self.set_pose(pose);
        self.set_sprinting(sprinting);
    }

    fn set_variant_by_key(&self, key: &Identifier) {
        if let Some(variant) = REGISTRY.cat_variants.by_key(key) {
            self.set_variant(variant);
        }
    }

    fn set_sound_variant_by_key(&self, key: &Identifier) {
        if let Some(sound_variant) = REGISTRY.cat_sound_variants.by_key(key) {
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

impl DefaultEntityPush for CatEntity {}

impl Entity for CatEntity {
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
        self.tick_sounds();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(CAT_VARIANT) {
            self.set_variant(variant.value());
        }
        if let Some(sound_variant) = item_stack.get(CAT_SOUND_VARIANT) {
            self.set_sound_variant(sound_variant.value());
        }
        if let Some(color) = item_stack.get(CAT_COLLAR) {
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

    fn is_stepping_carefully(&self) -> bool {
        self.is_crouching() || self.is_suppressing_bounce()
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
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
        nbt.insert(TAG_VARIANT, self.variant().key.to_string());
        nbt.insert(TAG_SOUND_VARIANT, self.sound_variant().key.to_string());
        nbt.insert(TAG_COLLAR_COLOR, self.collar_color().id() as i8);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.load_tamable_animal(nbt);
        if let Some(variant) = Self::read_key(nbt, TAG_VARIANT) {
            self.set_variant_by_key(&variant);
        }
        if let Some(sound_variant) = Self::read_key(nbt, TAG_SOUND_VARIANT) {
            self.set_sound_variant_by_key(&sound_variant);
        }
        self.set_collar_color(
            nbt.get(TAG_COLLAR_COLOR)
                .and_then(|tag| tag.codec_i8())
                .map_or(DEFAULT_COLLAR_COLOR, |id| DyeColor::by_id(i32::from(id))),
        );
    }
}

impl LivingEntity for CatEntity {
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
        Some(self.sound_set().hurt_sound)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(self.sound_set().death_sound)
    }

    fn die(&self, source: &DamageSource) {
        self.tamable_die(source);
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

impl AgeableMob for CatEntity {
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
        let (Some(partner), Some(kitten)) = (
            partner.downcast_ref::<Self>(),
            offspring.downcast_ref::<Self>(),
        ) else {
            return;
        };
        self.initialize_offspring(partner, kitten, &mut runtime_random());
    }
}

impl Animal for CatEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_cat_food(item_stack)
    }

    fn play_eating_sound(&self) {
        self.play_sound(self.sound_set().eat_sound, EAT_SOUND_VOLUME, SOUND_PITCH);
    }

    /// Vanilla `Cat.canMate`: two tame cats in love.
    fn can_mate(&self, partner: &dyn Animal) -> bool {
        self.is_tame()
            && partner
                .downcast_ref::<Self>()
                .is_some_and(TamableAnimal::is_tame)
            && self.uuid() != partner.uuid()
            && self.entity_type() == partner.entity_type()
            && self.is_in_love()
            && partner.is_in_love()
    }
}

impl Mob for CatEntity {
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

    /// Vanilla `Cat.customServerAiStep` replaces `Animal`'s without calling it; the love
    /// reset it skips also runs in `Animal.aiStep`.
    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        self.update_gait();
    }

    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        self.tamable_can_attack(target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        let sound_set = self.sound_set();
        Some(if !self.is_tame() {
            sound_set.stray_ambient_sound
        } else if self.is_in_love() {
            sound_set.purr_sound
        } else if rand::random_range(0..PURREOW_CHANCE) == 0 {
            sound_set.purreow_sound
        } else {
            sound_set.ambient_sound
        })
    }

    fn ambient_sound_interval(&self) -> i32 {
        AMBIENT_SOUND_INTERVAL
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        !self.is_tame() && self.tick_count() > DESPAWN_AGE
    }

    fn mob_can_be_leashed(&self) -> bool {
        true
    }

    /// Vanilla `Cat.finalizeSpawn`: like any ageable mob, then a coat by the spawn context
    /// and a random voice.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data =
            self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data);
        let mut random = runtime_random();
        if let Some(variant) = Self::select_variant(level, self.block_position(), &mut random) {
            self.set_variant(variant);
        }
        if let Some(sound_variant) = REGISTRY.cat_sound_variants.pick_random(&mut random) {
            self.set_sound_variant(sound_variant);
        }
        group_data
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        if self.is_tame() {
            if self.is_owned_by(player) {
                return self.owner_interact(player, hand, &item_stack);
            }
        } else if self.is_food(&item_stack) {
            Mob::use_player_item(self, player, hand);
            let _ = self.try_to_tame(player, &mut runtime_random());
            self.set_persistence_required();
            self.play_eating_sound();
            return InteractionResult::Success;
        }

        let result = Animal::mob_interact_animal(self, player, hand);
        if result.consumes_action() {
            self.set_persistence_required();
        }
        result
    }
}

impl PathfinderMob for CatEntity {}

impl OwnableEntity for CatEntity {
    fn owner_reference(&self) -> Option<EntityReference> {
        self.tamable_base.owner_reference()
    }
}

impl TamableAnimal for CatEntity {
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

    /// Vanilla `Cat.setTame`: also reassesses the stray's shyness.
    fn set_tame(&self, tame: bool, include_side_effects: bool) {
        self.default_set_tame(tame, include_side_effects);
        self.reassess_tame_goals();
    }
}

impl CatEntity {
    /// The cats within `radius` blocks and 8 up or down of `pos`, as `CatSpawner` counts
    /// them.
    pub(crate) fn count_near(world: &World, pos: BlockPos, radius: f64, vertical: f64) -> usize {
        let area = WorldAabb::single(pos.0).inflate_xyz(radius, vertical, radius);
        world
            .get_entities_in_aabb_matching(&area, |entity| entity.downcast_ref::<Self>().is_some())
            .len()
    }
}
