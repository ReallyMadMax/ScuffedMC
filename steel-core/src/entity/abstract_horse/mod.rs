//! Vanilla `AbstractHorse`: the foundation horses, donkeys, mules, llamas, skeleton and
//! zombie horses and camels share — taming by riding, saddles and body armor, the mount
//! inventory, steering and jumping, feeding, breeding inheritance and rearing.
//!
//! Concrete mobs implement [`AbstractHorse`] (and [`AbstractChestedHorse`] for chested
//! ones) with their vanilla overrides; `abstract_horse_entity!` wires the shared entity
//! traits to it.

mod attributes;
mod chested;
mod food;
mod glue;
mod mount_panic_goal;

use std::f32::consts::PI;
use std::sync::{Arc, LazyLock};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_math::trig;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::enchantment_effect::EnchantmentEffectComponent;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_types::{self, SoundType};
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt, sound_events, vanilla_attributes, vanilla_blocks,
    vanilla_game_events, vanilla_items,
};
use steel_utils::BlockStateId;
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::{Shared, SyncMutex};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;

#[cfg(test)]
pub(crate) use attributes::{JUMP_STRENGTH_RANGE, MAX_HEALTH_RANGE, MOVEMENT_SPEED_RANGE};
pub(crate) use attributes::{
    create_offspring_attribute, generate_jump_strength, generate_max_health, generate_speed,
    inherited_attributes,
};
pub(crate) use chested::{AbstractChestedHorse, CHESTED_BABY_SCALE, chested_baby_passenger};
pub(crate) use food::HorseFood;
pub(crate) use glue::abstract_horse_entity;
pub(crate) use mount_panic_goal::MountPanicGoal;

use crate::behavior::{ITEM_BEHAVIORS, InteractionResult};
use crate::entity::ai::goal::{
    BreedGoal, FloatGoal, FollowParentGoal, LookAtPlayerGoal, RandomLookAroundGoal,
    RandomStandGoal, RunAroundLikeCrazyGoal, TemptGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::player_rideable_jumping::player_jump_pending_scale;
use crate::entity::{
    AgeableMob, AgeableMobGroupData, Animal, Entity, EntityReference, EntitySpawnReason,
    LivingEntity, LivingEntityBase, Mob, MobBase, OwnableEntity, SharedEntity, SpawnGroupData,
};
use crate::inventory::container::{Container, SimpleContainer};
use crate::inventory::equipment::{EntityEquipment, EquipmentSlot, OwnedEntityEquipment};
use crate::inventory::lock::ContainerRef;
use crate::inventory::menu::kinds::open_horse_inventory;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `FLAG_TAME`.
const FLAG_TAME: i8 = 2;
/// Vanilla `FLAG_BRED`.
const FLAG_BRED: i8 = 8;
/// Vanilla `FLAG_EATING`: grazing or eating a haystack.
const FLAG_EATING: i8 = 16;
/// Vanilla `FLAG_STANDING`: rearing up.
const FLAG_STANDING: i8 = 32;
/// Vanilla `FLAG_OPEN_MOUTH`.
const FLAG_OPEN_MOUTH: i8 = 64;

/// Vanilla `INVENTORY_ROWS`: a mount inventory is three rows tall.
pub const INVENTORY_ROWS: usize = 3;
/// Vanilla `BABY_SCALE`.
pub const BABY_SCALE: f32 = 0.7;
/// Vanilla `LivingEntity.getAgeScale` for babies.
const LIVING_BABY_AGE_SCALE: f32 = 0.5;
/// Vanilla `getMaxTemper`.
const DEFAULT_MAX_TEMPER: i32 = 100;
/// Vanilla `getMaxSpawnClusterSize`.
const MAX_SPAWN_CLUSTER_SIZE: i32 = 6;
/// Vanilla `getSoundVolume`.
const SOUND_VOLUME: f32 = 0.8;
/// Vanilla `getAmbientSoundInterval`, in ticks.
const AMBIENT_SOUND_INTERVAL: i32 = 400;
/// Vanilla `finalizeSpawn`: the baby chance of a group without group data.
const BABY_SPAWN_CHANCE: f32 = 0.2;

/// Vanilla `hurtServer`: a hurt horse rears one time in this many.
const HURT_REAR_CHANCE: i32 = 3;
/// Vanilla `standIfPossible`: ticks a rear lasts.
const REAR_TICKS: i32 = 20;
/// Vanilla `tick`: ticks the mouth stays open after eating.
const OPEN_MOUTH_TICKS: i32 = 30;
/// Vanilla `aiStep`: ticks a grazing spell lasts.
const GRAZING_TICKS: i32 = 50;
/// Vanilla `aiStep`: an idle horse on grass starts grazing one tick in this many.
const START_GRAZING_CHANCE: i32 = 300;
/// Vanilla `aiStep`: a living horse heals one tick in this many.
const NATURAL_HEAL_CHANCE: i32 = 900;
/// Vanilla `aiStep`: the health each natural heal restores.
const NATURAL_HEAL_AMOUNT: f32 = 1.0;
/// Vanilla `eating`: eating sounds' pitch varies by up to this much each way.
const EATING_PITCH_SPREAD: f32 = 0.2;

/// Vanilla `causeFallDamage`: falls longer than this play the landing sound, in blocks.
const LAND_SOUND_FALL_DISTANCE: f64 = 1.0;
/// Vanilla `causeFallDamage`: the landing sound's volume.
const LAND_SOUND_VOLUME: f32 = 0.4;
/// Vanilla `playStepSound`: step sounds play at this share of the block's volume.
const STEP_SOUND_VOLUME_SCALE: f32 = 0.15;
/// Vanilla `playStepSound`: ridden gallops play the wood step for this many steps first.
const GALLOP_WARMUP_STEPS: i32 = 5;
/// Vanilla `playStepSound`: past the warm-up, every this many steps gallop.
const GALLOP_STEP_INTERVAL: i32 = 3;
/// Vanilla `playJumpSound`: the jump sound's volume.
pub(crate) const JUMP_SOUND_VOLUME: f32 = 0.4;

/// Vanilla `getRiddenInput`: sideways input is halved.
const SIDEWAYS_MOVE_SPEED_FACTOR: f32 = 0.5;
/// Vanilla `getRiddenInput`: backwards input is quartered.
const BACKWARDS_MOVE_SPEED_FACTOR: f32 = 0.25;
/// Vanilla `getRiddenRotation`: a mount takes half its rider's pitch.
const RIDDEN_PITCH_SCALE: f32 = 0.5;
/// Vanilla `executeRidersJump`: the forward push of a full jump.
const RIDERS_JUMP_FORWARD_IMPULSE: f32 = 0.4;

/// Vanilla `tick`: how fast the rearing animation rises each tick.
const STAND_ANIM_RISE: f32 = 0.4;
/// Vanilla `tick`: the rearing animation's constant step each tick.
const STAND_ANIM_STEP: f32 = 0.05;
/// Vanilla `tick`: the rearing animation's cubic fall-off.
const STAND_ANIM_FALL_CUBIC: f32 = 0.8;
/// Vanilla `tick`: how fast the rearing animation falls each tick.
const STAND_ANIM_FALL: f32 = 0.6;
/// Vanilla `getPassengerAttachmentPoint`: a rearing horse lifts its rider this much.
const REARING_PASSENGER_LIFT: f64 = 0.15;
/// Vanilla `getPassengerAttachmentPoint`: a rearing horse moves its rider back this much.
const REARING_PASSENGER_SHIFT: f64 = -0.7;

/// Runtime `AbstractHorse` fields outside the synced flags.
#[derive(Debug, Clone, Copy, PartialEq)]
struct AbstractHorseState {
    eating_counter: i32,
    mouth_counter: i32,
    stand_counter: i32,
    temper: i32,
    player_jump_pending_scale: f32,
    allow_stand_sliding: bool,
    stand_anim: f32,
    stand_anim_o: f32,
    gallop_sound_counter: i32,
}

impl AbstractHorseState {
    const fn new() -> Self {
        Self {
            eating_counter: 0,
            mouth_counter: 0,
            stand_counter: 0,
            temper: 0,
            player_jump_pending_scale: 0.0,
            allow_stand_sliding: false,
            stand_anim: 0.0,
            stand_anim_o: 0.0,
            gallop_sound_counter: 0,
        }
    }
}

/// Runtime state every [`AbstractHorse`] owns.
///
/// The equipment storage is also the [`Container`] the mount menu's saddle and body
/// slots edit, as vanilla `Mob.createEquipmentSlotContainer` exposes it.
pub struct AbstractHorseBase {
    state: SyncMutex<AbstractHorseState>,
    owner: SyncMutex<Option<EntityReference>>,
    inventory: SyncMutex<Shared<SimpleContainer>>,
    equipment: Shared<OwnedEntityEquipment>,
}

impl AbstractHorseBase {
    /// Creates the state of a horse without an inventory.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SyncMutex::new(AbstractHorseState::new()),
            owner: SyncMutex::new(None),
            inventory: SyncMutex::new(Arc::new(SyncMutex::new(SimpleContainer::new(0)))),
            equipment: Arc::new(SyncMutex::new(OwnedEntityEquipment::new())),
        }
    }

    /// The equipment storage to back the horse's [`crate::entity::LivingEntityBase`].
    #[must_use]
    pub const fn equipment(&self) -> &Shared<OwnedEntityEquipment> {
        &self.equipment
    }

    /// The player that tamed this horse, as vanilla `getOwnerReference`.
    #[must_use]
    pub fn owner_reference(&self) -> Option<EntityReference> {
        self.owner.lock().clone()
    }

    /// The living state of a new `entity_type` horse, its equipment backed by this
    /// horse's equipment container.
    #[must_use]
    pub fn new_living_base(&self, entity_type: EntityTypeRef) -> LivingEntityBase {
        let equipment: Shared<dyn EntityEquipment> = Arc::clone(&self.equipment) as _;
        LivingEntityBase::with_equipment(entity_type, equipment)
    }

    /// Vanilla `registerGoals`, before `addBehaviourGoals`: running wild under an
    /// untamed rider, breeding, following parents, strolling, looking around, and
    /// rearing when `can_perform_rearing`.
    pub fn register_goals(mob_base: &MobBase, can_perform_rearing: bool) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(1, RunAroundLikeCrazyGoal::new(1.2));
        goal_selector.add_goal(2, BreedGoal::new(1.0));
        goal_selector.add_goal(4, FollowParentGoal::new(1.0));
        goal_selector.add_goal(6, WaterAvoidingRandomStrollGoal::new(0.7));
        goal_selector.add_goal(7, LookAtPlayerGoal::new(6.0));
        goal_selector.add_goal(8, RandomLookAroundGoal::new());
        if can_perform_rearing {
            goal_selector.add_goal(9, RandomStandGoal::new());
        }
    }

    /// Vanilla `addBehaviourGoals`: floating, a panic that ignores mob riders, and
    /// following players holding `horse_tempt_items`.
    pub fn add_behaviour_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(0, FloatGoal::new(mob_base));
        goal_selector.add_goal(1, MountPanicGoal::new(1.2));
        goal_selector.add_goal(
            3,
            TemptGoal::new(
                1.25,
                |item_stack| {
                    REGISTRY
                        .items
                        .is_in_tag(item_stack.item(), &ItemTag::HORSE_TEMPT_ITEMS)
                },
                false,
            ),
        );
    }
}

impl Default for AbstractHorseBase {
    fn default() -> Self {
        Self::new()
    }
}

/// Unseeded runtime randomness for vanilla's `this.random` and `level.getRandom()`.
pub(crate) fn runtime_random() -> LegacyRandom {
    LegacyRandom::from_seed(rand::random())
}

/// Vanilla's `random.nextFloat() - random.nextFloat()` pitch jitter around 1.
pub(crate) fn jittered_pitch(spread: f32) -> f32 {
    1.0 + (rand::random::<f32>() - rand::random::<f32>()) * spread
}

/// A baby's dimensions: `entity_type`'s scaled by `scale`, with its passenger riding
/// at `passenger`, given at adult size (vanilla `withAttachments(...).scale(scale)`).
pub(crate) fn baby_dimensions(
    entity_type: EntityTypeRef,
    passenger: &'static [EntityAttachmentPoint],
    scale: f32,
) -> EntityDimensions {
    let adult = entity_type.dimensions;
    EntityDimensions::new_with_attachments(
        adult.width,
        adult.height,
        adult.eye_height,
        EntityAttachments::new(passenger, &[], &[], &[]),
    )
    .scale(scale)
}

/// A lazily built single passenger attachment, for [`baby_dimensions`].
pub(crate) type PassengerAttachment = LazyLock<[EntityAttachmentPoint; 1]>;

/// Whether two block sound types are the same vanilla `SoundType`.
fn is_same_sound_type(a: &SoundType, b: &SoundType) -> bool {
    a.volume.to_bits() == b.volume.to_bits()
        && a.pitch.to_bits() == b.pitch.to_bits()
        && a.break_sound.key == b.break_sound.key
        && a.step_sound.key == b.step_sound.key
        && a.place_sound.key == b.place_sound.key
        && a.hit_sound.key == b.hit_sound.key
        && a.fall_sound.key == b.fall_sound.key
}

/// Vanilla `isWoodSoundType`.
fn is_wood_sound_type(sound_type: &SoundType) -> bool {
    [
        sound_types::WOOD,
        sound_types::NETHER_WOOD,
        sound_types::STEM,
        sound_types::CHERRY_WOOD,
        sound_types::BAMBOO_WOOD,
    ]
    .iter()
    .any(|wood| is_same_sound_type(sound_type, wood))
}

/// Vanilla `AbstractHorse`, with the overridable methods its subclasses replace.
///
/// Methods named after a vanilla method run its `AbstractHorse` body; a subclass
/// override replaces the method in its impl.
pub trait AbstractHorse: Animal + OwnableEntity {
    /// Returns the shared horse state.
    fn abstract_horse_base(&self) -> &AbstractHorseBase;

    /// Reads the synced `DATA_ID_FLAGS` byte.
    fn horse_flags(&self) -> i8;

    /// Writes the synced `DATA_ID_FLAGS` byte.
    fn set_horse_flags(&self, flags: i8);

    /// Vanilla `getFlag`.
    fn get_flag(&self, flag: i8) -> bool {
        self.horse_flags() & flag != 0
    }

    /// Vanilla `setFlag`.
    fn set_flag(&self, flag: i8, value: bool) {
        let flags = self.horse_flags();
        self.set_horse_flags(if value { flags | flag } else { flags & !flag });
    }

    /// Whether this horse is tamed.
    fn is_tamed(&self) -> bool {
        self.get_flag(FLAG_TAME)
    }

    /// Sets whether this horse is tamed.
    fn set_tamed(&self, tamed: bool) {
        self.set_flag(FLAG_TAME, tamed);
    }

    /// Whether this horse was bred by players.
    fn is_bred(&self) -> bool {
        self.get_flag(FLAG_BRED)
    }

    /// Sets whether this horse was bred by players.
    fn set_bred(&self, bred: bool) {
        self.set_flag(FLAG_BRED, bred);
    }

    /// Whether this horse is grazing or eating a haystack.
    fn is_eating(&self) -> bool {
        self.get_flag(FLAG_EATING)
    }

    /// Sets whether this horse is grazing or eating a haystack.
    fn set_eating(&self, eating: bool) {
        self.set_flag(FLAG_EATING, eating);
    }

    /// Whether this horse is rearing.
    fn is_standing(&self) -> bool {
        self.get_flag(FLAG_STANDING)
    }

    /// Whether the mouth is open after eating.
    fn is_mouth_open(&self) -> bool {
        self.get_flag(FLAG_OPEN_MOUTH)
    }

    /// Vanilla `setOwner`.
    fn set_owner(&self, owner: Option<&SharedEntity>) {
        *self.abstract_horse_base().owner.lock() = owner.map(EntityReference::from_entity);
    }

    /// Vanilla `getTemper`: how close an untamed horse is to accepting its rider.
    fn temper(&self) -> i32 {
        self.abstract_horse_base().state.lock().temper
    }

    /// Vanilla `setTemper`.
    fn set_temper(&self, temper: i32) {
        self.abstract_horse_base().state.lock().temper = temper;
    }

    /// Vanilla `getMaxTemper`.
    fn max_temper(&self) -> i32 {
        DEFAULT_MAX_TEMPER
    }

    /// Vanilla `modifyTemper`: adds `amount`, kept within zero and the maximum.
    fn modify_temper(&self, amount: i32) -> i32 {
        let temper = (self.temper() + amount).clamp(0, self.max_temper());
        self.set_temper(temper);
        temper
    }

    /// Vanilla `canPerformRearing`.
    fn can_perform_rearing(&self) -> bool {
        true
    }

    /// Vanilla `canEatGrass`.
    fn can_eat_grass(&self) -> bool {
        true
    }

    /// Vanilla `isMobControlled`: a mob rider steers it, as for zombie horses.
    fn is_mob_controlled(&self) -> bool {
        false
    }

    /// Vanilla `canGallop`: chested horses only ever walk.
    fn can_gallop(&self) -> bool {
        true
    }

    /// Vanilla `getEatingSound`.
    fn eating_sound(&self) -> Option<SoundEventRef> {
        None
    }

    /// Vanilla `getAngrySound`.
    fn angry_sound(&self) -> Option<SoundEventRef> {
        None
    }

    /// Vanilla `getAmbientStandSound`.
    fn ambient_stand_sound(&self) -> Option<SoundEventRef> {
        self.ambient_sound()
    }

    /// Vanilla `getAmbientStandInterval`.
    fn ambient_stand_interval(&self) -> i32 {
        self.ambient_sound_interval()
    }

    /// Vanilla `playJumpSound`.
    fn play_jump_sound(&self) {
        self.play_sound(&sound_events::ENTITY_HORSE_JUMP, JUMP_SOUND_VOLUME, 1.0);
    }

    /// Vanilla `playGallopSound`.
    fn play_gallop_sound(&self, sound_type: &SoundType) {
        self.play_gallop_step(sound_type);
    }

    /// Vanilla `AbstractHorse.playGallopSound`, for overrides that add to it.
    fn play_gallop_step(&self, sound_type: &SoundType) {
        self.play_sound(
            &sound_events::ENTITY_HORSE_GALLOP,
            sound_type.volume * STEP_SOUND_VOLUME_SCALE,
            sound_type.pitch,
        );
    }

    /// Vanilla `AbstractHorse.playStepSound`: gallops while ridden, otherwise hooves
    /// on wood or plain steps, using snow's sound under a snow layer.
    fn play_horse_step_sound(&self, pos: steel_utils::BlockPos, block_state: BlockStateId) {
        if block_state.get_block().config.liquid {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let above = world.get_block_state(pos.above());
        let sound_type = if above.get_block() == &vanilla_blocks::SNOW {
            above.get_block().config.sound_type
        } else {
            block_state.get_block().config.sound_type
        };

        if self.is_vehicle() && self.can_gallop() {
            let gallop_sound_counter = self.next_gallop_sound_step();
            if gallop_sound_counter > GALLOP_WARMUP_STEPS
                && gallop_sound_counter % GALLOP_STEP_INTERVAL == 0
            {
                self.play_gallop_sound(&sound_type);
            } else if gallop_sound_counter <= GALLOP_WARMUP_STEPS {
                self.play_sound(
                    &sound_events::ENTITY_HORSE_STEP_WOOD,
                    sound_type.volume * STEP_SOUND_VOLUME_SCALE,
                    sound_type.pitch,
                );
            }
        } else if is_wood_sound_type(&sound_type) {
            self.play_sound(
                &sound_events::ENTITY_HORSE_STEP_WOOD,
                sound_type.volume * STEP_SOUND_VOLUME_SCALE,
                sound_type.pitch,
            );
        } else {
            let step = if AgeableMob::is_baby(self) {
                &sound_events::ENTITY_BABY_HORSE_STEP
            } else {
                &sound_events::ENTITY_HORSE_STEP
            };
            self.play_sound(
                step,
                sound_type.volume * STEP_SOUND_VOLUME_SCALE,
                sound_type.pitch,
            );
        }
    }

    /// Counts one more ridden step (vanilla `gallopSoundCounter++`), returning the count.
    fn next_gallop_sound_step(&self) -> i32 {
        let mut state = self.abstract_horse_base().state.lock();
        state.gallop_sound_counter += 1;
        state.gallop_sound_counter
    }

    // ---- Inventory ------------------------------------------------------------------

    /// Vanilla `getInventoryColumns`.
    fn inventory_columns(&self) -> usize {
        0
    }

    /// Vanilla `getInventorySize`.
    fn inventory_size(&self) -> usize {
        self.inventory_columns() * INVENTORY_ROWS
    }

    /// The horse's chest inventory, replaced whenever its size changes.
    fn inventory(&self) -> Shared<SimpleContainer> {
        Arc::clone(&self.abstract_horse_base().inventory.lock())
    }

    /// Vanilla `createInventory`: a fresh inventory of the current size keeping the
    /// items that still fit.
    fn create_inventory(&self) {
        let size = self.inventory_size();
        let mut inventory = self.abstract_horse_base().inventory.lock();
        let mut items = vec![ItemStack::empty(); size];
        {
            let old = inventory.lock();
            for (slot, item) in items.iter_mut().enumerate().take(old.get_container_size()) {
                *item = old.get_item(slot).clone();
            }
        }
        *inventory = Arc::new(SyncMutex::new(SimpleContainer::from_items(items)));
    }

    /// Vanilla `hasInventoryChanged`: whether `old` is no longer this horse's inventory.
    fn has_inventory_changed(&self, old: &ContainerRef) -> bool {
        ContainerRef::from(&self.inventory()).container_id() != old.container_id()
    }

    /// Vanilla `openCustomInventoryScreen`: tamed horses open their inventory to the
    /// player riding them, or to anyone while nobody does.
    fn open_custom_inventory_screen(&self, player: &Player) {
        if (!self.is_vehicle() || self.has_passenger(player)) && self.is_tamed() {
            self.open_horse_inventory(player);
        }
    }

    /// Vanilla `Player.openHorseInventory`.
    fn open_horse_inventory(&self, player: &Player) {
        let Some(horse) = self
            .level()
            .and_then(|world| world.get_entity_by_id(self.id()))
        else {
            return;
        };
        open_horse_inventory(player, &horse);
    }

    // ---- Food -----------------------------------------------------------------------

    /// Vanilla `fedFood`: eats the held stack when it does the horse any good.
    fn fed_food(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> InteractionResult {
        if !self.handle_eating(player, item_stack) {
            return InteractionResult::Pass;
        }
        Mob::use_player_item(self, player, hand);
        InteractionResult::SuccessServer
    }

    /// Vanilla `handleEating`: heals, grows, tempers and breeds by the food eaten.
    fn handle_eating(&self, player: &Player, item_stack: &ItemStack) -> bool {
        let food = HorseFood::of_horse(item_stack);
        let mut item_used = false;
        if food.breeds && self.is_tamed() && self.get_age() == 0 && !self.is_in_love() {
            item_used = true;
            self.set_in_love(Some(player));
        }
        self.apply_food(food, item_used)
    }

    /// The shared tail of vanilla `handleEating`: heals, ages up and tempers by `food`.
    fn apply_food(&self, food: HorseFood, mut item_used: bool) -> bool {
        if self.get_health() < self.get_max_health() && food.heal > 0.0 {
            self.heal(food.heal);
            item_used = true;
        }
        if AgeableMob::is_baby(self) && food.age_up > 0 && !self.is_age_locked() {
            // VANILLA CLIENT-LOCAL: the happy villager particle.
            self.age_up(food.age_up, false);
            item_used = true;
        }
        if food.temper > 0 && (item_used || !self.is_tamed()) && self.temper() < self.max_temper() {
            self.modify_temper(food.temper);
            item_used = true;
        }
        if item_used {
            self.eating();
            self.game_event(&vanilla_game_events::EAT);
        }
        item_used
    }

    /// Vanilla `eating`: opens the mouth and plays the eating sound.
    fn eating(&self) {
        self.open_mouth();
        self.play_eating_sound_jittered();
    }

    /// Plays the eating sound at full volume with vanilla's pitch jitter.
    fn play_eating_sound_jittered(&self) {
        if self.is_silent() {
            return;
        }
        if let (Some(sound), Some(world)) = (self.eating_sound(), self.level()) {
            world.play_sound_at(
                sound,
                self.sound_source(),
                self.position(),
                1.0,
                jittered_pitch(EATING_PITCH_SPREAD),
                None,
            );
        }
    }

    /// Vanilla `openMouth`.
    fn open_mouth(&self) {
        self.abstract_horse_base().state.lock().mouth_counter = 1;
        self.set_flag(FLAG_OPEN_MOUTH, true);
    }

    // ---- Rearing --------------------------------------------------------------------

    /// Vanilla `setStanding`: rears for `ticks`, interrupting any grazing.
    fn set_standing(&self, ticks: i32) {
        self.set_eating(false);
        self.set_flag(FLAG_STANDING, true);
        self.abstract_horse_base().state.lock().stand_counter = ticks;
    }

    /// Vanilla `clearStanding`.
    fn clear_standing(&self) {
        self.set_flag(FLAG_STANDING, false);
        self.abstract_horse_base().state.lock().stand_counter = 0;
    }

    /// Vanilla `standIfPossible`.
    fn stand_if_possible(&self) {
        if self.can_perform_rearing() {
            self.set_standing(REAR_TICKS);
        }
    }

    /// Vanilla `makeMad`: rears and neighs angrily unless already rearing.
    fn make_mad(&self) {
        if !self.is_standing() {
            self.stand_if_possible();
            self.make_sound(self.angry_sound());
        }
    }

    /// The share of the rearing animation shown last tick (vanilla `standAnimO`), which
    /// moves the rider.
    fn stand_anim_o(&self) -> f32 {
        self.abstract_horse_base().state.lock().stand_anim_o
    }

    // ---- Taming ---------------------------------------------------------------------

    /// Vanilla `tameWithName`.
    fn tame_with_name(&self, player: &Player) -> bool {
        let owner = self
            .level()
            .and_then(|world| world.get_entity_by_id(player.id()));
        self.set_owner(owner.as_ref());
        self.set_tamed(true);
        // TODO: Trigger `CriteriaTriggers.TAME_ANIMAL` once advancement criteria exist.
        self.broadcast_entity_event(EntityStatus::TamingSucceeded);
        true
    }

    // ---- Riding ---------------------------------------------------------------------

    /// Vanilla `doPlayerRide`: stops grazing and rearing, then mounts `player`
    /// facing the horse's way.
    fn do_player_ride(&self, player: &Player) {
        self.set_eating(false);
        self.clear_standing();
        player.set_rotation(self.rotation());
        if let Some(vehicle) = self
            .level()
            .and_then(|world| world.get_entity_by_id(self.id()))
        {
            player.start_riding(&vehicle);
        }
    }

    /// Vanilla `getControllingPassenger`: a saddled horse obeys its first rider when
    /// that is a player.
    fn horse_controlling_passenger(&self) -> Option<SharedEntity> {
        if self.is_saddled()
            && let Some(passenger) = self.first_passenger()
            && passenger.as_player().is_some()
        {
            return Some(passenger);
        }
        self.controlling_passenger_mob()
    }

    /// Vanilla `getRiddenRotation`: `(pitch, yaw)` taken from the rider.
    fn ridden_rotation(&self, controller: &Player) -> (f32, f32) {
        self.abstract_horse_ridden_rotation(controller)
    }

    /// Vanilla `AbstractHorse.getRiddenRotation`.
    fn abstract_horse_ridden_rotation(&self, controller: &Player) -> (f32, f32) {
        let (yaw, pitch) = controller.rotation();
        (pitch * RIDDEN_PITCH_SCALE, yaw)
    }

    /// The jump the rider released, waiting for the ground (vanilla
    /// `playerJumpPendingScale`).
    fn abstract_horse_pending_jump(&self) -> f32 {
        self.abstract_horse_base()
            .state
            .lock()
            .player_jump_pending_scale
    }

    /// Clears the waiting jump.
    fn clear_pending_jump(&self) {
        self.abstract_horse_base()
            .state
            .lock()
            .player_jump_pending_scale = 0.0;
    }

    /// Vanilla `tickRidden`.
    fn tick_horse_ridden(&self, controller: &Player, ridden_input: DVec3) {
        self.tick_abstract_horse_ridden(controller, ridden_input);
    }

    /// Vanilla `AbstractHorse.tickRidden`: turns with the rider and, where this side
    /// simulates the horse, jumps from the ground once the rider released the jump bar.
    fn tick_abstract_horse_ridden(&self, controller: &Player, ridden_input: DVec3) {
        let (pitch, yaw) = self.ridden_rotation(controller);
        self.set_rotation((yaw, pitch));
        self.base().set_old_yaw_to_current();
        self.set_y_body_rot(yaw);
        self.set_y_head_rot(yaw);
        if !self.can_simulate_movement() {
            return;
        }
        if ridden_input.z <= 0.0 {
            self.abstract_horse_base().state.lock().gallop_sound_counter = 0;
        }
        if self.on_ground() {
            let pending = self.abstract_horse_pending_jump();
            if pending > 0.0 && !self.is_jumping() {
                self.execute_riders_jump(pending, ridden_input);
            }
            self.clear_pending_jump();
        }
    }

    /// Vanilla `getRiddenInput`.
    fn horse_ridden_input(&self, controller: &Player) -> DVec3 {
        self.abstract_horse_ridden_input(controller)
    }

    /// Vanilla `AbstractHorse.getRiddenInput`: half-speed strafing, quarter-speed
    /// reversing, and standing still while rearing unless a jump started the rear.
    fn abstract_horse_ridden_input(&self, controller: &Player) -> DVec3 {
        let (pending, allow_stand_sliding) = {
            let state = self.abstract_horse_base().state.lock();
            (state.player_jump_pending_scale, state.allow_stand_sliding)
        };
        if self.on_ground() && pending == 0.0 && self.is_standing() && !allow_stand_sliding {
            return DVec3::ZERO;
        }
        let input = controller.travel_input();
        let sideways = input.sideways() * SIDEWAYS_MOVE_SPEED_FACTOR;
        let mut forward = input.forward();
        if forward <= 0.0 {
            forward *= BACKWARDS_MOVE_SPEED_FACTOR;
        }
        DVec3::new(f64::from(sideways), 0.0, f64::from(forward))
    }

    /// Vanilla `getRiddenSpeed`: the movement speed attribute.
    fn horse_ridden_speed(&self, _controller: &Player) -> f32 {
        self.attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32
    }

    /// Vanilla `executeRidersJump`: leaps by `amount` of the jump strength, pushed
    /// forward while the rider walks forward.
    fn execute_riders_jump(&self, amount: f32, input: DVec3) {
        let impulse = f64::from(self.get_jump_power_with_multiplier(amount));
        let velocity = self.velocity();
        self.set_velocity(DVec3::new(velocity.x, impulse, velocity.z));
        self.mark_velocity_sync();
        if input.z > 0.0 {
            let yaw = self.rotation().0 * (PI / 180.0);
            let sin = trig::sin(yaw);
            let cos = trig::cos(yaw);
            self.set_velocity(
                self.velocity()
                    + DVec3::new(
                        f64::from(-RIDERS_JUMP_FORWARD_IMPULSE * sin * amount),
                        0.0,
                        f64::from(RIDERS_JUMP_FORWARD_IMPULSE * cos * amount),
                    ),
            );
        }
    }

    /// Vanilla `onPlayerJump`, which the controlling side calls as the rider releases
    /// the jump bar: a saddled horse rears and queues the jump.
    fn on_player_jump(&self, jump_amount: i32) {
        if self.is_saddled() {
            self.queue_riders_jump(jump_amount);
        }
    }

    /// The saddled branch of vanilla `AbstractHorse.onPlayerJump`: a real jump rears
    /// and lets the horse slide, and the jump waits for the ground.
    fn queue_riders_jump(&self, jump_amount: i32) {
        let jump_amount = if jump_amount < 0 {
            0
        } else {
            self.abstract_horse_base().state.lock().allow_stand_sliding = true;
            self.stand_if_possible();
            jump_amount
        };
        let pending = player_jump_pending_scale(jump_amount);
        self.abstract_horse_base()
            .state
            .lock()
            .player_jump_pending_scale = pending;
    }

    /// Vanilla `canJump`.
    fn can_jump(&self) -> bool {
        self.is_saddled()
    }

    /// Vanilla `handleStartJump`: the rider started charging a jump.
    fn handle_start_jump(&self, _jump_scale: i32) {
        self.abstract_horse_base().state.lock().allow_stand_sliding = true;
        self.stand_if_possible();
        self.play_jump_sound();
    }

    /// Vanilla `handleStopJump`.
    fn handle_stop_jump(&self) {}

    /// Vanilla `getJumpCooldown`.
    fn jump_cooldown(&self) -> i32 {
        0
    }

    // TODO: Vanilla `getDismountLocationForPassenger` sets riders down beside the horse
    // (right, then left of it); Steel has no per-vehicle dismount location hook yet.

    /// Vanilla `getPassengerAttachmentPoint`: a rearing horse carries its rider higher
    /// and further back.
    fn horse_passenger_attachment_point(&self, passenger: &dyn Entity) -> DVec3 {
        let stand_anim_o = f64::from(self.stand_anim_o());
        let scale = f64::from(LivingEntity::get_scale(self) * self.horse_age_scale());
        let offset = DVec3::new(
            0.0,
            REARING_PASSENGER_LIFT * stand_anim_o * scale,
            REARING_PASSENGER_SHIFT * stand_anim_o * scale,
        );
        let yaw = f64::from(-self.rotation().0).to_radians() as f32;
        let (sin, cos) = (f64::from(trig::sin(yaw)), f64::from(trig::cos(yaw)));
        self.default_passenger_attachment_point(passenger)
            + DVec3::new(
                offset.x * cos + offset.z * sin,
                offset.y,
                offset.z * cos - offset.x * sin,
            )
    }

    /// Vanilla `LivingEntity.getAgeScale`, which scales rider positions.
    fn horse_age_scale(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            LIVING_BABY_AGE_SCALE
        } else {
            1.0
        }
    }

    // ---- Breeding -------------------------------------------------------------------

    /// Vanilla `canParent`: a tamed, healthy adult in love that nothing rides.
    fn can_parent(&self) -> bool {
        !self.is_vehicle()
            && !self.is_passenger()
            && self.is_tamed()
            && !AgeableMob::is_baby(self)
            && self.get_health() >= self.get_max_health()
            && self.is_in_love()
    }

    /// Vanilla `setOffspringAttributes`: `baby` blends health, jump strength and
    /// speed from this horse and `partner`.
    fn set_offspring_attributes(
        &self,
        partner: &dyn AgeableMob,
        baby: &dyn LivingEntity,
        random: &mut impl Random,
    ) where
        Self: Sized,
    {
        for (attribute, range) in inherited_attributes() {
            let own = self.attributes().lock().get_base_value(attribute);
            let partners = partner.attributes().lock().get_base_value(attribute);
            let (Some(own), Some(partners)) = (own, partners) else {
                continue;
            };
            if let Some(value) =
                create_offspring_attribute(own, partners, range.min, range.max, random)
            {
                baby.attributes().lock().set_base_value(attribute, value);
            }
        }
    }

    // ---- Spawning -------------------------------------------------------------------

    /// Vanilla `randomizeAttributes`.
    fn randomize_attributes(&self, _random: &mut LegacyRandom) {}

    /// Vanilla `AbstractHorse.finalizeSpawn`: groups default to a fifth babies, and the
    /// attributes are rolled.
    fn finalize_spawn_abstract_horse(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = group_data.unwrap_or(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_baby_spawn_chance(BABY_SPAWN_CHANCE),
        ));
        self.randomize_attributes(&mut runtime_random());
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, Some(group_data))
    }

    // ---- Interaction ----------------------------------------------------------------

    /// Vanilla `ItemStack.interactLivingEntity`: equips the held item if it equips
    /// on interaction, otherwise lets the item act on the horse.
    fn interact_with_held_item(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let result = LivingEntity::interact_living_entity_with_equippable(self, player, hand);
        if result != InteractionResult::Pass {
            return result;
        }
        let Some(living) = self.as_living_entity() else {
            return InteractionResult::Pass;
        };
        let mut inventory = player.inventory.lock();
        let item_stack = inventory.get_item_in_hand_mut(hand);
        ITEM_BEHAVIORS
            .get_behavior(item_stack.item())
            .interact_living_entity(item_stack, player, living, hand)
    }

    /// Vanilla `equipBodyArmor`.
    fn equip_body_armor(&self, player: &Player, hand: InteractionHand) {
        let armor = {
            let mut inventory = player.inventory.lock();
            if !self.is_equippable_in_slot(inventory.get_item_in_hand(hand), EquipmentSlot::Body) {
                return;
            }
            inventory.split_item_in_hand(hand, 1)
        };
        let previous = self
            .living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::Body, armor.clone());
        self.on_equip_item(EquipmentSlot::Body, &previous, &armor);
        self.set_guaranteed_drop(EquipmentSlot::Body);
    }

    /// Vanilla `AbstractHorse.mobInteract`: opens a tamed horse's inventory to a
    /// sneaking player, equips held equipment, or mounts the player.
    fn abstract_horse_mob_interact(
        &self,
        player: &Player,
        hand: InteractionHand,
    ) -> InteractionResult {
        if self.is_vehicle() || AgeableMob::is_baby(self) {
            return Animal::mob_interact_animal(self, player, hand);
        }
        if self.is_tamed() && player.is_secondary_use_active() {
            self.open_custom_inventory_screen(player);
            return InteractionResult::Success;
        }
        let item_stack = held_item(player, hand);
        if !item_stack.is_empty() {
            let result = self.interact_with_held_item(player, hand);
            if result.consumes_action() {
                return result;
            }
            if self.is_equippable_in_slot(&item_stack, EquipmentSlot::Body)
                && !self.is_wearing_body_armor()
            {
                self.equip_body_armor(player, hand);
                return InteractionResult::Success;
            }
        }
        self.do_player_ride(player);
        InteractionResult::Success
    }

    /// Vanilla `AbstractChestedHorse` equipping a held chest: whether it did.
    fn try_equip_chest(
        &self,
        _player: &Player,
        _hand: InteractionHand,
        _item_stack: &ItemStack,
    ) -> bool {
        false
    }

    /// The `mobInteract` horses, donkeys, mules and zombie horses share: feeds held
    /// food, rears at the players of untamed horses, equips chests, then falls back to
    /// [`Self::abstract_horse_mob_interact`]. With `age_lock_item`, babies let a held
    /// golden dandelion through to the age lock.
    fn tameable_horse_mob_interact(
        &self,
        player: &Player,
        hand: InteractionHand,
        age_lock_item: bool,
    ) -> InteractionResult {
        let should_open_inventory =
            !AgeableMob::is_baby(self) && self.is_tamed() && player.is_secondary_use_active();
        let age_locking = age_lock_item
            && AgeableMob::is_baby(self)
            && player.is_holding(&mut |item| item.is(&vanilla_items::GOLDEN_DANDELION));
        if self.is_vehicle() || should_open_inventory || age_locking {
            return self.abstract_horse_mob_interact(player, hand);
        }
        let item_stack = held_item(player, hand);
        if !item_stack.is_empty() {
            if self.is_food(&item_stack) {
                return self.fed_food(player, hand, &item_stack);
            }
            if !self.is_tamed() {
                self.make_mad();
                return InteractionResult::Success;
            }
            if self.try_equip_chest(player, hand, &item_stack) {
                return InteractionResult::Success;
            }
        }
        self.abstract_horse_mob_interact(player, hand)
    }

    // ---- Ticking --------------------------------------------------------------------

    /// Vanilla `AbstractHorse.tick` after `super.tick()`: closes the mouth, ends rears
    /// and moves the rearing animation the rider follows.
    fn tick_abstract_horse(&self) {
        let (close_mouth, stop_standing) = {
            let mut state = self.abstract_horse_base().state.lock();
            let mut close_mouth = false;
            if state.mouth_counter > 0 {
                state.mouth_counter += 1;
                if state.mouth_counter > OPEN_MOUTH_TICKS {
                    state.mouth_counter = 0;
                    close_mouth = true;
                }
            }
            let mut stop_standing = false;
            if state.stand_counter > 0 {
                state.stand_counter -= 1;
                stop_standing = state.stand_counter <= 0;
            }
            (close_mouth, stop_standing)
        };
        if close_mouth {
            self.set_flag(FLAG_OPEN_MOUTH, false);
        }
        if stop_standing {
            self.clear_standing();
        }
        // VANILLA CLIENT-LOCAL: the tail, sprint, eating and mouth animations.
        let standing = self.is_standing();
        let mut state = self.abstract_horse_base().state.lock();
        state.stand_anim_o = state.stand_anim;
        if standing {
            state.stand_anim += (1.0 - state.stand_anim) * STAND_ANIM_RISE + STAND_ANIM_STEP;
            state.stand_anim = state.stand_anim.min(1.0);
        } else {
            state.allow_stand_sliding = false;
            let anim = state.stand_anim;
            state.stand_anim += (STAND_ANIM_FALL_CUBIC * anim * anim * anim - anim)
                * STAND_ANIM_FALL
                - STAND_ANIM_STEP;
            state.stand_anim = state.stand_anim.max(0.0);
        }
    }

    /// Vanilla `AbstractHorse.aiStep` after `super.aiStep()`: heals slowly, grazes on
    /// grass and follows its mother.
    fn ai_step_abstract_horse(&self) {
        if !Entity::is_alive(self) {
            return;
        }
        if rand::random_range(0..NATURAL_HEAL_CHANCE) == 0 && self.living_base().death_time() == 0 {
            self.heal(NATURAL_HEAL_AMOUNT);
        }
        if self.can_eat_grass() {
            if !self.is_eating()
                && !self.is_vehicle()
                && rand::random_range(0..START_GRAZING_CHANCE) == 0
                && self.level().is_some_and(|world| {
                    world
                        .get_block_state(self.block_position().below())
                        .get_block()
                        == &vanilla_blocks::GRASS_BLOCK
                })
            {
                self.set_eating(true);
            }
            if self.is_eating() {
                let done = {
                    let mut state = self.abstract_horse_base().state.lock();
                    state.eating_counter += 1;
                    let done = state.eating_counter > GRAZING_TICKS;
                    if done {
                        state.eating_counter = 0;
                    }
                    done
                };
                if done {
                    self.set_eating(false);
                }
            }
        }
        // Vanilla `followMommy` only builds a path to a bred baby's parent and never
        // follows it, so nothing observable happens; Steel skips the search.
    }

    /// Vanilla `AbstractHorse.hurtServer` after a successful hit: rears one time in three.
    fn after_hurt_abstract_horse(&self, was_hurt: bool) {
        if was_hurt && rand::random_range(0..HURT_REAR_CHANCE) == 0 {
            self.stand_if_possible();
        }
    }

    /// Vanilla `AbstractHorse.causeFallDamage`: lands audibly, takes the fall damage
    /// and passes the fall on to its riders.
    fn cause_horse_fall_damage(
        &self,
        fall_distance: f64,
        damage_modifier: f32,
        source: &DamageSource,
    ) -> bool {
        if fall_distance > LAND_SOUND_FALL_DISTANCE {
            let land = if AgeableMob::is_baby(self) {
                &sound_events::ENTITY_BABY_HORSE_LAND
            } else {
                &sound_events::ENTITY_HORSE_LAND
            };
            self.play_sound(land, LAND_SOUND_VOLUME, 1.0);
        }
        let damage = self.calculate_fall_damage(fall_distance, damage_modifier);
        if damage <= 0 {
            return false;
        }
        if let Some(world) = self.level() {
            self.hurt(&world, source, damage as f32);
        }
        self.propagate_fall_to_passengers(fall_distance, damage_modifier, source);
        self.play_block_fall_sound();
        true
    }

    /// Vanilla `AbstractHorse.dropEquipment`: also drops the inventory.
    fn drop_abstract_horse_equipment(&self) {
        self.drop_preserved_equipment();
        let items: Vec<ItemStack> = self.inventory().lock().items().to_vec();
        for item in items {
            if !item.is_empty()
                && !item.has_enchantment_effect(EnchantmentEffectComponent::PreventEquipmentDrop)
            {
                self.spawn_at_location(item, 0.0);
            }
        }
    }

    /// Vanilla `onElasticLeashPull`: a pulled horse stops grazing.
    fn on_elastic_leash_pull_abstract_horse(&self) {
        self.check_fall_distance_accumulation();
        if self.is_eating() {
            self.set_eating(false);
        }
    }

    /// Vanilla `canUseSlot`: only tamed adults take a saddle.
    fn can_use_slot_abstract_horse(&self, slot: EquipmentSlot) -> bool {
        slot != EquipmentSlot::Saddle
            || Entity::is_alive(self) && !AgeableMob::is_baby(self) && self.is_tamed()
    }

    /// Vanilla `canDispenserEquipIntoSlot`: tamed horses take saddles and armor.
    fn can_dispenser_equip_into_slot_abstract_horse(&self, slot: EquipmentSlot) -> bool {
        (slot == EquipmentSlot::Body || slot == EquipmentSlot::Saddle) && self.is_tamed()
            || Mob::can_pick_up_loot(self)
    }

    // ---- Saving ---------------------------------------------------------------------

    /// Vanilla `AbstractHorse.addAdditionalSaveData`.
    fn save_abstract_horse(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert("EatingHaystack", i8::from(self.is_eating()));
        nbt.insert("Bred", i8::from(self.is_bred()));
        nbt.insert("Temper", self.temper());
        nbt.insert("Tame", i8::from(self.is_tamed()));
        if let Some(owner) = self.owner_reference() {
            owner.store(nbt, "Owner");
        }
    }

    /// Vanilla `AbstractHorse.readAdditionalSaveData`.
    fn load_abstract_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_eating(
            nbt.byte_value("EatingHaystack")
                .is_some_and(|value| value != 0),
        );
        self.set_bred(nbt.byte_value("Bred").is_some_and(|value| value != 0));
        self.set_temper(nbt.int_value("Temper").unwrap_or(0));
        self.set_tamed(nbt.byte_value("Tame").is_some_and(|value| value != 0));
        *self.abstract_horse_base().owner.lock() = EntityReference::read(&nbt, "Owner");
    }

    // ---- Hooks the shared entity traits route through ----------------------------

    /// Vanilla `getHurtSound`.
    fn horse_hurt_sound(&self, source: &DamageSource) -> Option<SoundEventRef>;

    /// Vanilla `getDeathSound`.
    fn horse_death_sound(&self) -> Option<SoundEventRef>;

    /// Vanilla `getAmbientSound`.
    fn horse_ambient_sound(&self) -> Option<SoundEventRef>;

    /// Vanilla `getSoundVolume`.
    fn horse_sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    /// Vanilla `getAmbientSoundInterval`.
    fn horse_ambient_sound_interval(&self) -> i32 {
        AMBIENT_SOUND_INTERVAL
    }

    /// Vanilla `getMaxSpawnClusterSize`.
    fn horse_max_spawn_cluster_size(&self) -> i32 {
        MAX_SPAWN_CLUSTER_SIZE
    }

    /// Vanilla `playStepSound`.
    fn horse_step_sound(&self, pos: steel_utils::BlockPos, block_state: BlockStateId) {
        self.play_horse_step_sound(pos, block_state);
    }

    /// Vanilla `getEquipSound`: saddles creak like a horse's.
    fn horse_equip_sound(&self, slot: EquipmentSlot, stack: &ItemStack) -> Option<SoundEventRef> {
        if slot == EquipmentSlot::Saddle {
            return Some(&sound_events::ENTITY_HORSE_SADDLE);
        }
        equippable_equip_sound(slot, stack)
    }

    /// The baby's dimensions (vanilla `BABY_DIMENSIONS`).
    fn horse_baby_dimensions(&self) -> EntityDimensions;

    /// Vanilla `getDefaultDimensions`.
    fn default_dimensions(&self, _pose: EntityPose) -> EntityDimensions {
        if AgeableMob::is_baby(self) {
            self.horse_baby_dimensions()
        } else {
            self.entity_type().dimensions
        }
    }

    /// Vanilla `applyImplicitComponents`.
    fn apply_horse_item_components(&self, _item_stack: &ItemStack) {}

    /// Vanilla `addAdditionalSaveData`.
    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_abstract_horse(nbt);
    }

    /// Vanilla `readAdditionalSaveData`.
    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_horse(nbt);
    }

    /// Vanilla `tick` after `super.tick()`.
    fn tick_horse(&self) {
        self.tick_abstract_horse();
    }

    /// Vanilla `aiStep`.
    fn ai_step_horse(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.ai_step_abstract_horse();
        result
    }

    /// Vanilla `customServerAiStep`.
    fn custom_server_ai_step_horse(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    /// Vanilla `isImmobile`: grazing and rearing horses stand still.
    fn horse_is_immobile(&self) -> bool {
        self.is_dead_or_dying() && self.is_vehicle() && self.is_saddled()
            || self.is_eating()
            || self.is_standing()
    }

    /// Vanilla `canUseSlot`.
    fn horse_can_use_slot(&self, slot: EquipmentSlot) -> bool {
        self.can_use_slot_abstract_horse(slot)
    }

    /// Vanilla `dropEquipment`.
    fn drop_horse_equipment(&self) {
        self.drop_abstract_horse_equipment();
    }

    /// Vanilla `canAgeUp`.
    fn horse_can_age_up(&self) -> bool {
        AgeableMob::is_baby(self) && !self.is_age_locked()
    }

    /// Vanilla `getBreedOffspring`.
    fn horse_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity>;

    /// Vanilla `isFood`.
    fn horse_is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::HORSE_FOOD)
    }

    /// Vanilla `canMate`: `AbstractHorse` mates with nothing.
    fn horse_can_mate(&self, _partner: &dyn Animal) -> bool {
        false
    }

    /// Vanilla `canFallInLove`.
    fn horse_can_fall_in_love(&self) -> bool {
        self.in_love_time() <= 0
    }

    /// Vanilla `finalizeSpawn`.
    fn finalize_horse_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_abstract_horse(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `mobInteract`.
    fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        self.abstract_horse_mob_interact(player, hand)
    }

    /// Vanilla `removeWhenFarAway`.
    fn horse_remove_when_far_away(&self, dist_sqr: f64) -> bool {
        self.remove_when_far_away_animal(dist_sqr)
    }

    /// Vanilla `canBeLeashed`.
    fn horse_can_be_leashed(&self) -> bool {
        !self.is_enemy()
    }

    /// Vanilla `supportQuadLeash`.
    fn horse_support_quad_leash(&self) -> bool {
        true
    }

    /// Vanilla `onElasticLeashPull`.
    fn horse_on_elastic_leash_pull(&self) {
        self.on_elastic_leash_pull_abstract_horse();
    }

    /// Vanilla `followLeashSpeed`.
    fn horse_follow_leash_speed(&self) -> f64 {
        1.0
    }
}

/// The equip sound of `stack`'s equippable component for `slot`, which vanilla
/// `LivingEntity.getEquipSound` plays.
pub(crate) fn equippable_equip_sound(
    slot: EquipmentSlot,
    stack: &ItemStack,
) -> Option<SoundEventRef> {
    let equippable = stack.get_equippable()?;
    (slot == equippable.slot)
        .then(|| equippable.equip_sound.registry_ref())
        .flatten()
}

/// A copy of the stack `player` holds in `hand`.
pub(crate) fn held_item(player: &Player, hand: InteractionHand) -> ItemStack {
    let inventory = player.inventory.lock();
    let item_stack = inventory.get_item_in_hand(hand);
    item_stack.copy_with_count(item_stack.count())
}
