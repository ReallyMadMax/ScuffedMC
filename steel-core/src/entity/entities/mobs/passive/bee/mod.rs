//! Vanilla `Bee`: a flying, neutral animal that pollinates flowers, brings the nectar home
//! to its hive, grows crops on the way, and stings whoever angers it, dying soon after.
//!
//! VANILLA CLIENT-LOCAL: the nectar drip particles and roll animation of `Bee.tick`, and
//! the leash offset, only matter to the client.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, DoubleBlockHalf};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::BeeEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_blocks,
    vanilla_damage_types, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::{Difficulty, InteractionHand};
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::{BLOCK_BEHAVIORS, InteractionResult};
use crate::block_entity::entities::BeehiveBlockEntity;
use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::control::FlyingMoveControl;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entity::compute_modified_friction;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, Entity, EntityBase, EntityBaseLoad,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, MobEffectInstance, NeutralMob,
    PathfinderMob, PersistentAnger, SharedEntity, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{LevelReader, World};
use goals::register_goals;

const TAG_HIVE_POS: &str = "hive_pos";
const TAG_FLOWER_POS: &str = "flower_pos";
const TAG_HAS_NECTAR: &str = "HasNectar";
const TAG_HAS_STUNG: &str = "HasStung";
const TAG_TICKS_SINCE_POLLINATION: &str = "TicksSincePollination";
const TAG_CANNOT_ENTER_HIVE_TICKS: &str = "CannotEnterHiveTicks";
const TAG_CROPS_GROWN_SINCE_POLLINATION: &str = "CropsGrownSincePollination";

/// Vanilla `DATA_FLAGS_ID` bits.
const FLAG_ROLL: i8 = 2;
const FLAG_HAS_STUNG: i8 = 4;
const FLAG_HAS_NECTAR: i8 = 8;
/// Vanilla `STING_DEATH_COUNTDOWN`: a bee that stung dies within this many ticks.
const STING_DEATH_COUNTDOWN: i32 = 1200;
/// A stung bee rolls for death every this many ticks.
const STING_DEATH_ROLL_INTERVAL: i32 = 5;
/// Vanilla `TICKS_BEFORE_GOING_TO_KNOWN_FLOWER`.
const TICKS_BEFORE_GOING_TO_KNOWN_FLOWER: i32 = 600;
/// Vanilla `TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME`.
const TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME: i32 = 3600;
/// Vanilla `aiStep`: an angry bee rolls while its target is closer than this, squared.
const ROLL_DISTANCE_SQR: f64 = 4.0;
/// Vanilla `MAX_CROPS_GROWABLE`.
const MAX_CROPS_GROWABLE: i32 = 10;
/// Vanilla `POISON_SECONDS_NORMAL` and `POISON_SECONDS_HARD`.
const POISON_SECONDS_NORMAL: i32 = 10;
const POISON_SECONDS_HARD: i32 = 18;
/// Vanilla `TOO_FAR_DISTANCE`: hives and flowers farther than this are forgotten.
const TOO_FAR_DISTANCE: f64 = 48.0;
/// Vanilla `customServerAiStep`: a bee drowns after this many ticks in water...
const MAX_UNDER_WATER_TICKS: i32 = 20;
/// ...taking this much damage each tick.
const DROWN_DAMAGE: f32 = 1.0;
/// Vanilla `COOLDOWN_BEFORE_LOCATING_NEW_HIVE` and `COOLDOWN_BEFORE_LOCATING_NEW_FLOWER`.
const COOLDOWN_BEFORE_LOCATING_NEW_HIVE: i32 = 200;
const COOLDOWN_BEFORE_LOCATING_NEW_FLOWER: i32 = 200;
/// Vanilla `MIN_FIND_FLOWER_RETRY_COOLDOWN` and `MAX_FIND_FLOWER_RETRY_COOLDOWN`.
const MIN_FIND_FLOWER_RETRY_COOLDOWN: i32 = 20;
const MAX_FIND_FLOWER_RETRY_COOLDOWN: i32 = 60;
/// Vanilla `aiStep` checks the hive every this many ticks.
const HIVE_VALIDATION_INTERVAL: i32 = 20;
/// Vanilla `PERSISTENT_ANGER_TIME`, `TimeUtil.rangeOfSeconds(20, 39)`, in seconds.
const PERSISTENT_ANGER_SECONDS_MIN: i64 = 20;
const PERSISTENT_ANGER_SECONDS_MAX: i64 = 39;
/// Vanilla `getWalkTargetValue`: air, anything else.
const AIR_WALK_TARGET_VALUE: f32 = 10.0;
const BLOCKED_WALK_TARGET_VALUE: f32 = 0.0;
/// Vanilla `FlyingMoveControl(this, 20, true)`.
const MAX_TURN: i32 = 20;
const HOVERS_IN_PLACE: bool = true;
/// Vanilla `createNavigation`'s `setRequiredPathLength(48.0F)`.
const REQUIRED_PATH_LENGTH: f32 = 48.0;
/// Vanilla's constructor: bees avoid fire, water, cocoa and fences, and water borders.
const IMPASSABLE_MALUS: f32 = -1.0;
const WATER_BORDER_MALUS: f32 = 16.0;
/// Vanilla `getSoundVolume`.
const SOUND_VOLUME: f32 = 0.4;
const STING_SOUND_VOLUME: f32 = 1.0;
const STING_SOUND_PITCH: f32 = 1.0;
/// Vanilla `TICKS_PER_FLAP`, `Mth.ceil(1.4959966F)`.
const TICKS_PER_FLAP: i32 = 2;
/// Vanilla `jumpInLiquid`: a bee in liquid rises this much each tick.
const LIQUID_JUMP_SPEED: f64 = 0.01;
/// Vanilla `omnidirectionalAirMover`: bees keep the horizontal air drag vertically too.
const OMNIDIRECTIONAL_AIR_DRAG: f32 = 0.91;

/// Bee state kept outside the synced data.
struct BeeState {
    time_since_sting: i32,
    /// Vanilla `ticksWithoutNectarSinceExitingHive`.
    ticks_without_nectar_since_exiting_hive: i32,
    stay_out_of_hive_countdown: i32,
    num_crops_grown_since_pollination: i32,
    remaining_cooldown_before_locating_new_hive: i32,
    remaining_cooldown_before_locating_new_flower: i32,
    saved_flower_pos: Option<BlockPos>,
    hive_pos: Option<BlockPos>,
    under_water_ticks: i32,
    /// Vanilla `BeePollinateGoal.pollinating`, which the navigation, look control,
    /// hive goals and `hurtServer` read.
    pollinating: bool,
    /// Vanilla `BeeGoToHiveGoal.blacklistedTargets`, which the locate goal reads.
    blacklisted_hives: Vec<BlockPos>,
}

/// A bee.
#[entity_behavior(class = "Bee")]
pub struct BeeEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<BeeEntityData>,
    /// Holds the anger target; the end time lives in the synced data, as in vanilla.
    persistent_anger: SyncMutex<PersistentAnger>,
    move_control: FlyingMoveControl,
    state: SyncMutex<BeeState>,
}

// SAFETY: The owner-scoped type key uniquely identifies BeeEntity.
unsafe impl DowncastType for BeeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/bee");
}

impl BeeEntity {
    /// Creates a new bee.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved bee.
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
            malus.set(PathType::Fire, IMPASSABLE_MALUS);
            malus.set(PathType::Water, IMPASSABLE_MALUS);
            malus.set(PathType::WaterBorder, WATER_BORDER_MALUS);
            malus.set(PathType::Cocoa, IMPASSABLE_MALUS);
            malus.set(PathType::Fence, IMPASSABLE_MALUS);
        }
        {
            let follow_range = living_base
                .attributes()
                .lock()
                .required_value(vanilla_attributes::FOLLOW_RANGE);
            let mut navigation = mob_base.navigation().lock();
            navigation.set_navigation_type(NavigationType::Flying);
            navigation.set_can_open_doors(false);
            navigation.set_can_float(false);
            navigation.set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
        }
        register_goals(&mob_base);
        let mut entity_data = BeeEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            persistent_anger: SyncMutex::new(PersistentAnger::new()),
            move_control: FlyingMoveControl::new(MAX_TURN, HOVERS_IN_PLACE),
            state: SyncMutex::new(BeeState {
                time_since_sting: 0,
                ticks_without_nectar_since_exiting_hive: 0,
                stay_out_of_hive_countdown: 0,
                num_crops_grown_since_pollination: 0,
                remaining_cooldown_before_locating_new_hive: 0,
                remaining_cooldown_before_locating_new_flower: Self::flower_retry_cooldown(),
                saved_flower_pos: None,
                hive_pos: None,
                under_water_ticks: 0,
                pollinating: false,
                blacklisted_hives: Vec::new(),
            }),
        }
    }

    /// Vanilla `Mth.nextInt(random, 20, 60)`: how long a bee waits before looking for a
    /// flower again.
    fn flower_retry_cooldown() -> i32 {
        rand::random_range(MIN_FIND_FLOWER_RETRY_COOLDOWN..=MAX_FIND_FLOWER_RETRY_COOLDOWN)
    }

    fn is_bee_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::BEE_FOOD)
    }

    /// Vanilla `attractsBees`: a dry `bee_attractive` block, and only a sunflower's top half.
    #[must_use]
    pub fn attracts_bees(state: BlockStateId) -> bool {
        if !state.get_block().has_tag(&BlockTag::BEE_ATTRACTIVE) {
            return false;
        }
        if state.try_get_value(&BlockStateProperties::WATERLOGGED) == Some(true) {
            return false;
        }
        state.get_block() != &vanilla_blocks::SUNFLOWER
            || state.try_get_value(&BlockStateProperties::DOUBLE_BLOCK_HALF)
                == Some(DoubleBlockHalf::Upper)
    }

    fn flag(&self, flag: i8) -> bool {
        *self.entity_data.lock().flags.get() & flag != 0
    }

    fn set_flag(&self, flag: i8, value: bool) {
        let mut entity_data = self.entity_data.lock();
        let flags = *entity_data.flags.get();
        entity_data
            .flags
            .set(if value { flags | flag } else { flags & !flag });
    }

    /// Whether the bee carries nectar home.
    #[must_use]
    pub fn has_nectar(&self) -> bool {
        self.flag(FLAG_HAS_NECTAR)
    }

    fn set_has_nectar(&self, has_nectar: bool) {
        if has_nectar {
            self.reset_ticks_without_nectar_since_exiting_hive();
        }
        self.set_flag(FLAG_HAS_NECTAR, has_nectar);
    }

    /// Whether the bee lost its stinger and is dying.
    #[must_use]
    pub fn has_stung(&self) -> bool {
        self.flag(FLAG_HAS_STUNG)
    }

    fn set_has_stung(&self, has_stung: bool) {
        self.set_flag(FLAG_HAS_STUNG, has_stung);
    }

    /// Whether the bee rolls at its target, as angry bees do up close.
    #[must_use]
    pub fn is_rolling(&self) -> bool {
        self.flag(FLAG_ROLL)
    }

    fn set_rolling(&self, rolling: bool) {
        self.set_flag(FLAG_ROLL, rolling);
    }

    /// The flower the bee remembers.
    #[must_use]
    pub fn saved_flower_pos(&self) -> Option<BlockPos> {
        self.state.lock().saved_flower_pos
    }

    /// Whether the bee remembers a flower.
    #[must_use]
    pub fn has_saved_flower_pos(&self) -> bool {
        self.saved_flower_pos().is_some()
    }

    /// Makes the bee remember the flower at `pos`.
    pub fn set_saved_flower_pos(&self, pos: BlockPos) {
        self.state.lock().saved_flower_pos = Some(pos);
    }

    /// The hive the bee belongs to.
    #[must_use]
    pub fn hive_pos(&self) -> Option<BlockPos> {
        self.state.lock().hive_pos
    }

    /// Whether the bee has a hive.
    #[must_use]
    pub fn has_hive(&self) -> bool {
        self.hive_pos().is_some()
    }

    /// Makes the hive at `pos` the bee's home.
    pub fn set_hive_pos(&self, pos: BlockPos) {
        self.state.lock().hive_pos = Some(pos);
    }

    fn clear_hive_pos(&self) {
        self.state.lock().hive_pos = None;
    }

    /// Keeps the bee out of hives for `ticks`.
    pub fn set_stay_out_of_hive_countdown(&self, ticks: i32) {
        self.state.lock().stay_out_of_hive_countdown = ticks;
    }

    /// Ticks left before the bee may enter a hive again.
    #[must_use]
    pub fn stay_out_of_hive_countdown(&self) -> i32 {
        self.state.lock().stay_out_of_hive_countdown
    }

    /// Vanilla `ticksWithoutNectarSinceExitingHive`.
    #[must_use]
    pub fn ticks_without_nectar_since_exiting_hive(&self) -> i32 {
        self.state.lock().ticks_without_nectar_since_exiting_hive
    }

    fn reset_ticks_without_nectar_since_exiting_hive(&self) {
        self.state.lock().ticks_without_nectar_since_exiting_hive = 0;
    }

    /// Crops grown since the bee last pollinated.
    #[must_use]
    pub fn crops_grown_since_pollination(&self) -> i32 {
        self.state.lock().num_crops_grown_since_pollination
    }

    fn increment_crops_grown_since_pollination(&self) {
        self.state.lock().num_crops_grown_since_pollination += 1;
    }

    /// Vanilla `dropOffNectar`: the hive took the nectar.
    pub fn drop_off_nectar(&self) {
        self.set_has_nectar(false);
        self.state.lock().num_crops_grown_since_pollination = 0;
    }

    /// Whether the bee is pollinating a flower.
    #[must_use]
    pub fn is_pollinating(&self) -> bool {
        self.state.lock().pollinating
    }

    fn set_pollinating(&self, pollinating: bool) {
        self.state.lock().pollinating = pollinating;
    }

    fn is_tired_of_looking_for_nectar(&self) -> bool {
        self.ticks_without_nectar_since_exiting_hive() > TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME
    }

    /// Vanilla `dropHive`.
    fn drop_hive(&self) {
        let mut state = self.state.lock();
        state.hive_pos = None;
        state.remaining_cooldown_before_locating_new_hive = COOLDOWN_BEFORE_LOCATING_NEW_HIVE;
    }

    /// Vanilla `dropFlower`.
    fn drop_flower(&self) {
        let mut state = self.state.lock();
        state.saved_flower_pos = None;
        state.remaining_cooldown_before_locating_new_flower = Self::flower_retry_cooldown();
    }

    /// Vanilla `closerThan`: the bee's block is closer than `distance` to `pos`.
    fn closer_than(&self, pos: BlockPos, distance: f64) -> bool {
        pos.closer_than(self.block_position(), distance)
    }

    fn is_too_far_away(&self, pos: BlockPos) -> bool {
        !self.closer_than(pos, TOO_FAR_DISTANCE)
    }

    /// Runs `f` on vanilla `getBeehiveBlockEntity`: the hive, while it is close enough and
    /// there.
    fn with_beehive<R>(&self, f: impl FnOnce(&BeehiveBlockEntity) -> R) -> Option<R> {
        let hive_pos = self.hive_pos()?;
        if self.is_too_far_away(hive_pos) {
            return None;
        }
        BeehiveBlockEntity::with_at(&*self.level()?, hive_pos, f)
    }

    fn is_hive_valid(&self) -> bool {
        self.with_beehive(|_| ()).is_some()
    }

    fn is_hive_near_fire(&self) -> bool {
        self.with_beehive(BeehiveBlockEntity::is_fire_nearby)
            .unwrap_or(false)
    }

    fn does_hive_have_space(world: &World, pos: BlockPos) -> bool {
        BeehiveBlockEntity::with_at(world, pos, |hive| !hive.is_full()).unwrap_or(false)
    }

    /// Vanilla `wantsToEnterHive`.
    fn wants_to_enter_hive(&self) -> bool {
        if self.stay_out_of_hive_countdown() > 0
            || self.is_pollinating()
            || self.has_stung()
            || self.target().is_some()
        {
            return false;
        }
        let wants_to_enter_hive = self.has_nectar()
            || self.is_tired_of_looking_for_nectar()
            || self.level().is_some_and(|world| world.bees_stay_in_hive());
        wants_to_enter_hive && !self.is_hive_near_fire()
    }

    /// The bee's sting: vanilla `doHurtTarget`.
    fn sting(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        let damage_source = DamageSource::direct(&vanilla_damage_types::STING, Arc::clone(entity));
        // Vanilla truncates the attack damage to whole points.
        let damage = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::ATTACK_DAMAGE) as i32 as f32;
        let was_hurt = target.hurt(world, &damage_source, damage);
        if !was_hurt {
            return false;
        }

        let context = EnchantmentPostAttackContext::new(target, &damage_source);
        enchantment_helper::do_post_attack_effects(world, target.as_ref(), &context);
        if let Some(living_target) = target.as_living_entity() {
            living_target.set_stinger_count(living_target.stinger_count() + 1);
            let poison_seconds = match world.difficulty() {
                Difficulty::Normal => POISON_SECONDS_NORMAL,
                Difficulty::Hard => POISON_SECONDS_HARD,
                Difficulty::Peaceful | Difficulty::Easy => 0,
            };
            if poison_seconds > 0 {
                living_target.add_mob_effect_with_source(
                    MobEffectInstance::with_duration(
                        vanilla_mob_effects::POISON,
                        poison_seconds * steel_utils::TICKS_PER_SECOND,
                        0,
                    ),
                    Some(self),
                );
            }
        }
        self.set_has_stung(true);
        self.stop_being_angry();
        self.play_sound(
            &sound_events::ENTITY_BEE_STING,
            STING_SOUND_VOLUME,
            STING_SOUND_PITCH,
        );
        true
    }

    /// Vanilla `customServerAiStep`, which never calls `Animal.customServerAiStep`.
    fn tick_server_ai(&self, world: &World) {
        let has_stung = self.has_stung();
        let in_water = self.is_in_water();
        let (drowning, sting_death_roll) = {
            let mut state = self.state.lock();
            if in_water {
                state.under_water_ticks += 1;
            } else {
                state.under_water_ticks = 0;
            }
            let sting_death_roll = has_stung.then(|| {
                state.time_since_sting += 1;
                state.time_since_sting
            });
            (
                state.under_water_ticks > MAX_UNDER_WATER_TICKS,
                sting_death_roll,
            )
        };
        if drowning {
            self.hurt_server(
                world,
                &DamageSource::environment(&vanilla_damage_types::DROWN),
                DROWN_DAMAGE,
            );
        }
        if let Some(time_since_sting) = sting_death_roll
            && time_since_sting % STING_DEATH_ROLL_INTERVAL == 0
            && rand::random_range(
                0..(STING_DEATH_COUNTDOWN - time_since_sting).clamp(1, STING_DEATH_COUNTDOWN),
            ) == 0
        {
            self.hurt_server(
                world,
                &DamageSource::environment(&vanilla_damage_types::GENERIC),
                self.get_health(),
            );
        }
        if !self.has_nectar() {
            self.state.lock().ticks_without_nectar_since_exiting_hive += 1;
        }
        self.update_persistent_anger(world, false);
    }

    /// The bee half of vanilla `aiStep`.
    fn tick_counters(&self) {
        {
            let state = &mut *self.state.lock();
            for countdown in [
                &mut state.stay_out_of_hive_countdown,
                &mut state.remaining_cooldown_before_locating_new_hive,
                &mut state.remaining_cooldown_before_locating_new_flower,
            ] {
                if *countdown > 0 {
                    *countdown -= 1;
                }
            }
        }
        let should_roll = self.is_angry()
            && !self.has_stung()
            && self.target().is_some_and(|target| {
                target.position().distance_squared(self.position()) < ROLL_DISTANCE_SQR
            });
        self.set_rolling(should_roll);
        if self.tick_count() % HIVE_VALIDATION_INTERVAL == 0 && !self.is_hive_valid() {
            self.clear_hive_pos();
        }
    }

    fn save_block_pos(nbt: &mut NbtCompound, key: &str, pos: Option<BlockPos>) {
        if let Some(pos) = pos {
            nbt.insert(key, NbtTag::IntArray(vec![pos.x(), pos.y(), pos.z()]));
        }
    }

    fn load_block_pos(nbt: BorrowedNbtCompoundView<'_, '_>, key: &str) -> Option<BlockPos> {
        nbt.int_array(key)
            .filter(|position| position.len() == 3)
            .map(|position| BlockPos::new(position[0], position[1], position[2]))
    }
}

impl Entity for BeeEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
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

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn check_fall_damage(
        self: Arc<Self>,
        _vertical_movement: f64,
        _on_ground: bool,
        _on_state: BlockStateId,
        _pos: BlockPos,
        _world: &Arc<World>,
    ) {
    }

    fn is_flapping(&self) -> bool {
        !self.on_ground() && self.tick_count() % TICKS_PER_FLAP == 0
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        Self::save_block_pos(nbt, TAG_HIVE_POS, self.hive_pos());
        Self::save_block_pos(nbt, TAG_FLOWER_POS, self.saved_flower_pos());
        nbt.insert(TAG_HAS_NECTAR, i8::from(self.has_nectar()));
        nbt.insert(TAG_HAS_STUNG, i8::from(self.has_stung()));
        {
            let state = self.state.lock();
            nbt.insert(
                TAG_TICKS_SINCE_POLLINATION,
                state.ticks_without_nectar_since_exiting_hive,
            );
            nbt.insert(
                TAG_CANNOT_ENTER_HIVE_TICKS,
                state.stay_out_of_hive_countdown,
            );
            nbt.insert(
                TAG_CROPS_GROWN_SINCE_POLLINATION,
                state.num_crops_grown_since_pollination,
            );
        }
        self.add_persistent_anger_save_data(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_has_nectar(
            nbt.byte_value(TAG_HAS_NECTAR)
                .is_some_and(|value| value != 0),
        );
        self.set_has_stung(
            nbt.byte_value(TAG_HAS_STUNG)
                .is_some_and(|value| value != 0),
        );
        {
            let mut state = self.state.lock();
            state.ticks_without_nectar_since_exiting_hive =
                nbt.int_value(TAG_TICKS_SINCE_POLLINATION).unwrap_or(0);
            state.stay_out_of_hive_countdown =
                nbt.int_value(TAG_CANNOT_ENTER_HIVE_TICKS).unwrap_or(0);
            state.num_crops_grown_since_pollination = nbt
                .int_value(TAG_CROPS_GROWN_SINCE_POLLINATION)
                .unwrap_or(0);
            state.hive_pos = Self::load_block_pos(nbt, TAG_HIVE_POS);
            state.saved_flower_pos = Self::load_block_pos(nbt, TAG_FLOWER_POS);
        }
        self.read_persistent_anger_save_data(nbt);
    }
}

impl LivingEntity for BeeEntity {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_BEE_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_BEE_DEATH)
    }

    /// Vanilla `hurtServer`: getting hurt interrupts pollinating.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source) {
            return false;
        }
        self.set_pollinating(false);
        self.default_hurt_server(world, source, amount)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.tick_counters();
        result
    }

    /// Vanilla `jumpInLiquid`: bees drift up out of liquids.
    fn jump_in_liquid(&self, _fluid_tag: &Identifier) {
        self.set_velocity(self.velocity() + DVec3::new(0.0, LIQUID_JUMP_SPEED, 0.0));
    }

    /// Vanilla `omnidirectionalAirMover`: the horizontal air drag applies vertically too.
    fn air_travel_vertical_friction(&self, _horizontal_friction: f32) -> f32 {
        compute_modified_friction(
            OMNIDIRECTIONAL_AIR_DRAG,
            self.attributes()
                .lock()
                .required_value(vanilla_attributes::AIR_DRAG_MODIFIER) as f32,
        )
    }
}

impl AgeableMob for BeeEntity {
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
}

impl Animal for BeeEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_bee_food(item_stack)
    }
}

impl Mob for BeeEntity {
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

    /// Vanilla's bee navigation stands still while the bee pollinates.
    fn tick_path_navigation(&self) {
        if !self.is_pollinating() {
            PathfinderMob::tick_pathfinder_path_navigation(self);
        }
    }

    fn tick_move_control(&self) {
        self.move_control.tick(self);
    }

    /// Vanilla `BeeLookControl.tick`: an angry bee does not turn its head.
    fn tick_look_control(&self) {
        if !self.is_angry() {
            self.mob_tick_look_control();
        }
    }

    /// Vanilla `BeeLookControl.resetXRotOnTick`: a pollinating bee keeps its pitch.
    fn look_control_resets_x_rot(&self) -> bool {
        !self.is_pollinating()
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.tick_server_ai(&world);
        }
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        None
    }

    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        self.sting(entity, world, target)
    }

    /// Vanilla `mobInteract`: flowers with a bee interaction effect, wither roses and open
    /// eyeblossoms, hurt the bee instead of making it fall in love.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let held = player.inventory.lock().get_item_in_hand(hand).clone();
        if self.is_food(&held)
            && let Some(block) = held.item().block
            && let Some(effect) = BLOCK_BEHAVIORS.get_behavior(block).bee_interaction_effect()
        {
            self.use_player_item(player, hand);
            self.add_mob_effect(effect);
            return InteractionResult::Success;
        }
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl NeutralMob for BeeEntity {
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
        let ticks_per_second = i64::from(steel_utils::TICKS_PER_SECOND);
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_SECONDS_MIN * ticks_per_second
                ..=PERSISTENT_ANGER_SECONDS_MAX * ticks_per_second,
        ));
    }
}

impl PathfinderMob for BeeEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if level.get_block_state(pos).is_air() {
            AIR_WALK_TARGET_VALUE
        } else {
            BLOCKED_WALK_TARGET_VALUE
        }
    }

    /// Vanilla's bee navigation stops above anything but air.
    fn is_stable_destination(&self, pos: BlockPos) -> bool {
        self.level()
            .is_some_and(|world| !world.get_block_state(pos.below()).is_air())
    }
}
