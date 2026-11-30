//! Vanilla `HappyGhast`: a rideable flying animal that hatches from a dried ghast.
//!
//! Adults drift with goals and a [`GhastMoveControl`], carry up to four riders once
//! harnessed, and hold still while a player stands on them. Babies (ghastlings) fly
//! with a brain, flying navigation and a [`FlyingMoveControl`]; growing up swaps the
//! controls, navigation and AI as vanilla's `ageBoundaryReached` does.

mod ai;
mod controls;
mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::{DEG_TO_RAD, trig, wrap_degrees};
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::HappyGhastEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, WorldAabb,
};

pub use ai::HappyGhastAi;
use controls::{HappyGhastLookControl, HappyGhastMoveControl};

use crate::behavior::{ITEM_BEHAVIORS, InteractionResult};
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::{FlyingMoveControl, GhastMoveControl, LookControl, MoveControl};
use crate::entity::ai::goal::RandomFloatAroundGoal;
use crate::entity::ai::navigation::{NavigationType, PathNavigation};
use crate::entity::damage::DamageSource;
use crate::entity::leash::Leashable;
use crate::entity::mob::block_pos_distance_sqr;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, LivingEntitySyncedData, Mob, MobBase, MoveResult, PathfinderMob,
    SharedEntity, SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `getMaxSpawnClusterSize`: happy ghasts spawn alone.
const MAX_SPAWN_CLUSTER_SIZE: i32 = 1;
/// Vanilla `HappyGhast.BABY_SCALE`: a ghastling's size relative to an adult.
const BABY_SCALE: f32 = 0.2375;
/// Vanilla `BABY_DIMENSIONS`' eye height.
const BABY_EYE_HEIGHT: f32 = 0.468_75;
/// Vanilla `MAX_SCALE`: the scale attribute cannot make it bigger than this.
const MAX_SCALE: f32 = 1.0;
/// Most riders it carries at once.
const MAX_PASSENGERS: usize = 4;
/// Vanilla `STILL_TIMEOUT_ON_LOAD_GRACE_PERIOD`: the still timeout only counts down
/// once the ghast has existed this many ticks.
const STILL_TIMEOUT_ON_LOAD_GRACE_PERIOD: i32 = 60;
/// Vanilla `MAX_STILL_TIMEOUT`: ticks it stays still after a reason to.
const MAX_STILL_TIMEOUT: i32 = 10;
/// Ticks a quad-leashed mob keeps it flagged as a leash holder.
const LEASH_HOLDER_TIME: i32 = 5;
/// Vanilla `SMALL_RESTRICTION_RADIUS` and `LARGE_RESTRICTION_RADIUS`, in blocks.
const SMALL_RESTRICTION_RADIUS: i32 = 32;
const LARGE_RESTRICTION_RADIUS: i32 = 64;
/// Vanilla `RESTRICTION_RADIUS_BUFFER`: the home moves once this far beyond its radius.
const RESTRICTION_RADIUS_BUFFER: i32 = 16;
/// Vanilla `FAST_HEALING_TICKS` and `SLOW_HEALING_TICKS`: ticks between heals in
/// clouds or rain, and otherwise.
const FAST_HEALING_TICKS: i32 = 20;
const SLOW_HEALING_TICKS: i32 = 600;
const HEAL_AMOUNT: f32 = 1.0;
/// Vanilla `WANDER_GROUND_DISTANCE`: wander spots need a block this close.
const WANDER_GROUND_DISTANCE: i32 = 16;
/// It flies at this many times its flying speed attribute.
const TRAVEL_SPEED_SCALE: f32 = 5.0 / 3.0;
/// Rider input is scaled by this many times the flying speed.
const RIDDEN_SPEED_SCALE: f32 = 3.9;
/// Flying backwards pitches and moves at this fraction of forwards.
const RIDDEN_BACKWARDS_SCALE: f32 = -0.5;
/// Holding jump lifts the ghast by this much input.
const RIDDEN_JUMP_LIFT: f32 = 0.5;
/// The ghast pitches by this fraction of its rider's pitch.
const RIDDEN_PITCH_SCALE: f32 = 0.5;
/// The ghast turns this fraction of the way towards its rider's yaw each tick.
const RIDDEN_TURN_SPEED: f32 = 0.08;
/// Riders make ambient sounds this many times rarer.
const RIDDEN_AMBIENT_SOUND_INTERVAL_SCALE: i32 = 6;
const ADULT_SOUND_VOLUME: f32 = 4.0;
/// The harness goggle sounds play at vanilla `Entity.playSound`'s defaults.
const GOGGLES_SOUND_VOLUME: f32 = 1.0;
const GOGGLES_SOUND_PITCH: f32 = 1.0;
const BABY_SOUND_VOLUME: f32 = 1.0;
const VOICE_PITCH: f32 = 1.0;
const ADULT_AGE_SCALE: f32 = 1.0;
/// Vanilla `getWalkTargetValue`: air with ground right below it, other air, and
/// anything else.
const HOVER_OVER_GROUND_WALK_TARGET_VALUE: f32 = 10.0;
const AIR_WALK_TARGET_VALUE: f32 = 5.0;
const BLOCKED_WALK_TARGET_VALUE: f32 = 0.0;
/// Vanilla `scanPlayerAboveGhast`: how far around and above its box a player stops it.
const PLAYER_SCAN_HORIZONTAL_MARGIN: f64 = 1.0;
const PLAYER_SCAN_BOTTOM_EPSILON: f64 = 1.0e-5_f32 as f64;
const PLAYER_SCAN_HEIGHT_FRACTION: f64 = 0.5;
/// Vanilla `leashElasticDistance` and `leashSnapDistance`, in blocks.
const LEASH_ELASTIC_DISTANCE: f64 = 10.0;
const LEASH_SNAP_DISTANCE: f64 = 16.0;
/// Baby flying controls: vanilla `FlyingMoveControl(this, 180, true)`.
const BABY_MAX_TURN: i32 = 180;
const BABY_HOVERS_IN_PLACE: bool = true;
/// Adult moves are careful: vanilla `GhastMoveControl(this, true, ...)`.
const ADULT_MOVES_CAREFULLY: bool = true;
/// Vanilla `BabyFlyingPathNavigation.setRequiredPathLength(48.0F)`.
const BABY_REQUIRED_PATH_LENGTH: f32 = 48.0;
/// Vanilla's saved still timeout field.
const STILL_TIMEOUT_TAG: &str = "still_timeout";

static BRAIN_SENSORS: [SensorType<HappyGhastEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::food_temptations(),
    SensorType::nearest_adult_any_type(),
    SensorType::nearest_players(),
];
static BRAIN_PROVIDER: BrainProvider<HappyGhastEntity> =
    BrainProvider::new(&BRAIN_SENSORS, HappyGhastAi::activities);

/// Server-side state that is not synced.
struct HappyGhastState {
    leash_holder_time: i32,
    server_still_timeout: i32,
    move_control: HappyGhastMoveControl,
    look_control: HappyGhastLookControl,
}

/// A happy ghast or ghastling.
#[entity_behavior(class = "HappyGhast", spawn_rule)]
pub struct HappyGhastEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<HappyGhastEntityData>,
    state: SyncMutex<HappyGhastState>,
}

// SAFETY: The owner-scoped type key uniquely identifies HappyGhastEntity.
unsafe impl DowncastType for HappyGhastEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/happy_ghast");
}

impl HappyGhastEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new adult happy ghast.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved happy ghast.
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
        let mut entity_data = HappyGhastEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let ghast = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(HappyGhastState {
                leash_holder_time: 0,
                server_still_timeout: 0,
                move_control: HappyGhastMoveControl::Ghast(GhastMoveControl::new(
                    ADULT_MOVES_CAREFULLY,
                )),
                look_control: HappyGhastLookControl::HappyGhast,
            }),
        };
        BRAIN_PROVIDER.make_brain(ghast.living_base.brain());
        ghast
    }

    /// The adult goals (vanilla `registerGoals`); babies have none.
    fn register_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(
            goals::FLOAT_PRIORITY,
            goals::HappyGhastFloatGoal::new(mob_base),
        );
        goal_selector.add_goal(goals::TEMPT_PRIORITY, goals::tempt_goal());
        goal_selector.add_goal(
            goals::RANDOM_FLOAT_PRIORITY,
            RandomFloatAroundGoal::new(WANDER_GROUND_DISTANCE),
        );
    }

    /// Whether `item_stack` is happy ghast food, which speeds up a ghastling's growth.
    #[must_use]
    pub fn is_happy_ghast_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::HAPPY_GHAST_FOOD)
    }

    /// Whether clients are told it stays still.
    #[must_use]
    pub fn stays_still(&self) -> bool {
        *self.entity_data.lock().stays_still.get()
    }

    /// Whether a quad-leashed mob is tied to it.
    #[must_use]
    pub fn is_leash_holder(&self) -> bool {
        *self.entity_data.lock().is_leash_holder.get()
    }

    /// Ticks left before it may move again.
    #[must_use]
    pub fn server_still_timeout(&self) -> i32 {
        self.state.lock().server_still_timeout
    }

    /// Whether it holds still, for a player standing on it or a rider getting off.
    #[must_use]
    pub fn is_on_still_timeout(&self) -> bool {
        self.stays_still() || self.server_still_timeout() > 0
    }

    fn set_server_still_timeout(&self, server_still_timeout: i32) {
        // TODO: vanilla also sends tracking players a full position sync when a still
        // timeout starts; Steel's tracker owns the position codec and has no out-of-pass
        // sync yet, so the next tracker pass sends it.
        self.state.lock().server_still_timeout = server_still_timeout;
        self.entity_data
            .lock()
            .stays_still
            .set(server_still_timeout > 0);
    }

    fn set_leash_holder(&self, is_leash_holder: bool) {
        self.entity_data.lock().is_leash_holder.set(is_leash_holder);
    }

    /// Vanilla `babyGhastSetup`: flying controls and navigation, and no goals.
    fn baby_ghast_setup(&self) {
        {
            let mut state = self.state.lock();
            state.move_control = HappyGhastMoveControl::Flying(FlyingMoveControl::new(
                BABY_MAX_TURN,
                BABY_HOVERS_IN_PLACE,
            ));
            state.look_control = HappyGhastLookControl::Default;
        }
        self.reset_controls();
        let follow_range = self.follow_range();
        {
            let mut navigation = PathNavigation::new();
            navigation.set_navigation_type(NavigationType::BabyFlying);
            navigation.set_can_open_doors(false);
            navigation.set_can_float(true);
            navigation.set_required_path_length(BABY_REQUIRED_PATH_LENGTH, follow_range);
            *self.mob_base.navigation().lock() = navigation;
        }
        self.set_server_still_timeout(0);
        self.remove_all_goals(|_| true);
    }

    /// Vanilla `adultGhastSetup`: ghast controls, ground navigation, the adult goals,
    /// and a reset brain.
    fn adult_ghast_setup(&self) {
        {
            let mut state = self.state.lock();
            state.move_control =
                HappyGhastMoveControl::Ghast(GhastMoveControl::new(ADULT_MOVES_CAREFULLY));
            state.look_control = HappyGhastLookControl::HappyGhast;
        }
        self.reset_controls();
        *self.mob_base.navigation().lock() = PathNavigation::new();
        self.remove_all_goals(|_| true);
        Self::register_goals(&self.mob_base);
        let brain = self.living_base.brain();
        if let Some(world) = self.level()
            && let Some(entity) = world.get_entity_by_id(self.id())
        {
            brain.stop_all(&world, &entity);
        }
        brain.clear_memories();
    }

    /// Vanilla replaces the move and look controls with fresh ones.
    fn reset_controls(&self) {
        let mut controls = self.mob_base.controls().lock();
        controls.move_control = MoveControl::new();
        controls.look_control = LookControl::new();
    }

    fn follow_range(&self) -> f64 {
        self.attributes()
            .lock()
            .required_value(vanilla_attributes::FOLLOW_RANGE)
    }

    fn flying_speed(&self) -> f64 {
        self.attributes()
            .lock()
            .required_value(vanilla_attributes::FLYING_SPEED)
    }

    /// Vanilla `getHappyGhastRestrictionRadius`.
    fn restriction_radius(&self) -> i32 {
        if !AgeableMob::is_baby(self) && !self.is_wearing_body_armor() {
            LARGE_RESTRICTION_RADIUS
        } else {
            SMALL_RESTRICTION_RADIUS
        }
    }

    /// Vanilla `checkRestriction`: keeps a free ghast's home around where it is.
    fn check_restriction(&self) {
        if self.is_leashed() || self.is_vehicle() {
            return;
        }

        let radius = self.restriction_radius();
        let block_position = self.block_position();
        let max_home_distance = f64::from(radius + RESTRICTION_RADIUS_BUFFER);
        if !self.has_home()
            || block_pos_distance_sqr(self.home_position(), block_position)
                >= max_home_distance * max_home_distance
            || radius != self.home_radius()
        {
            self.set_home_to(block_position, radius);
        }
    }

    /// Vanilla `continuousHeal`: heals slowly, faster in clouds or rain.
    #[expect(
        clippy::float_cmp,
        reason = "vanilla only heals while health differs exactly from the maximum"
    )]
    fn continuous_heal(&self) {
        let Some(world) = self.level() else {
            return;
        };
        if !Entity::is_alive(self)
            || self.living_base.death_time() != 0
            || self.get_max_health() == self.get_health()
        {
            return;
        }

        let is_fast_healing =
            self.is_in_clouds() || world.has_precipitation_at(self.block_position());
        let interval = if is_fast_healing {
            FAST_HEALING_TICKS
        } else {
            SLOW_HEALING_TICKS
        };
        if self.tick_count() % interval == 0 {
            self.heal(HEAL_AMOUNT);
        }
    }

    /// Vanilla `scanPlayerAboveGhast`: whether a player stands on top of it, not
    /// riding another happy ghast.
    fn scan_player_above_ghast(&self) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        let bounding_box = self.bounding_box();
        let detection_box = WorldAabb::new(
            bounding_box.min_x() - PLAYER_SCAN_HORIZONTAL_MARGIN,
            bounding_box.max_y() - PLAYER_SCAN_BOTTOM_EPSILON,
            bounding_box.min_z() - PLAYER_SCAN_HORIZONTAL_MARGIN,
            bounding_box.max_x() + PLAYER_SCAN_HORIZONTAL_MARGIN,
            bounding_box.max_y() + bounding_box.height() * PLAYER_SCAN_HEIGHT_FRACTION,
            bounding_box.max_z() + PLAYER_SCAN_HORIZONTAL_MARGIN,
        );

        let mut found = false;
        world.players.iter_players(|_, player| {
            if player.is_spectator() {
                return true;
            }
            let root_position = match player.root_vehicle() {
                Some(root) if root.downcast_ref::<Self>().is_some() => return true,
                Some(root) => root.position(),
                None => player.position(),
            };
            found = detection_box.contains(root_position);
            !found
        });
        found
    }

    /// Vanilla `doPlayerRide`.
    fn do_player_ride(&self, player: &Player) {
        if let Some(world) = self.level()
            && let Some(vehicle) = world.get_entity_by_id(self.id())
        {
            player.start_riding(&vehicle);
        }
    }

    /// Vanilla `ItemStack.interactLivingEntity`: equips the held item if it equips on
    /// interaction, otherwise lets the item act on the ghast.
    fn interact_with_held_item(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let result = LivingEntity::interact_living_entity_with_equippable(self, player, hand);
        if result != InteractionResult::Pass {
            return result;
        }

        let mut inventory = player.inventory.lock();
        let item_stack = inventory.get_item_in_hand_mut(hand);
        ITEM_BEHAVIORS
            .get_behavior(item_stack.item())
            .interact_living_entity(item_stack, player, self, hand)
    }

    /// The dimensions of a ghastling (vanilla `BABY_DIMENSIONS`).
    fn baby_dimensions(&self) -> EntityDimensions {
        EntityDimensions {
            eye_height: BABY_EYE_HEIGHT,
            ..self.entity_type.dimensions.scale(BABY_SCALE)
        }
    }
}

impl DefaultEntityPush for HappyGhastEntity {}

impl Entity for HappyGhastEntity {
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

        let leash_holder_time = {
            let mut state = self.state.lock();
            if state.leash_holder_time > 0 {
                state.leash_holder_time -= 1;
            }
            state.leash_holder_time
        };
        self.set_leash_holder(leash_holder_time > 0);

        let server_still_timeout = self.server_still_timeout();
        if server_still_timeout > 0 {
            let server_still_timeout = if self.tick_count() > STILL_TIMEOUT_ON_LOAD_GRACE_PERIOD {
                server_still_timeout - 1
            } else {
                server_still_timeout
            };
            self.set_server_still_timeout(server_still_timeout);
        }
        if self.scan_player_above_ghast() {
            self.set_server_still_timeout(MAX_STILL_TIMEOUT);
        }
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = if AgeableMob::is_baby(self) {
            self.baby_dimensions()
        } else {
            self.entity_type
                .dimensions
                .scale(LivingEntity::get_age_scale(self))
        };
        dimensions.scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        if let Some(display) = sync_dirty_mob_effects(&self.living_base, &self.entity_data) {
            self.entity_data
                .set_base_glowing_flag(self.has_glowing_tag() || display.glowing);
        }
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

    fn on_climbable(&self) -> bool {
        false
    }

    /// Only adults can be collided with: by other happy ghasts while ridden, and by
    /// anything while it holds still.
    fn can_be_collided_with(&self, other: Option<&dyn Entity>) -> bool {
        if AgeableMob::is_baby(self) || !Entity::is_alive(self) {
            return false;
        }
        if self.is_vehicle() && other.is_some_and(|other| other.downcast_ref::<Self>().is_some()) {
            return true;
        }
        self.is_on_still_timeout()
    }

    fn is_flying_vehicle(&self) -> bool {
        !AgeableMob::is_baby(self)
    }

    fn controlling_passenger(&self) -> Option<SharedEntity> {
        if self.is_wearing_body_armor()
            && !self.is_on_still_timeout()
            && let Some(passenger) = self.first_passenger()
            && passenger.as_player().is_some()
        {
            return Some(passenger);
        }
        self.controlling_passenger_mob()
    }

    fn can_add_passenger(&self, _passenger: &dyn Entity) -> bool {
        self.passengers().len() < MAX_PASSENGERS
    }

    /// The goggles come down for the first rider, who keeps it moving unless a player
    /// also stands on top of it.
    fn on_passenger_added(&self, _passenger: &dyn Entity) {
        if self.passengers().len() == 1 {
            self.play_sound(
                &sound_events::ENTITY_HAPPY_GHAST_HARNESS_GOGGLES_DOWN,
                GOGGLES_SOUND_VOLUME,
                GOGGLES_SOUND_PITCH,
            );
        }
        if !self.scan_player_above_ghast() {
            self.set_server_still_timeout(0);
        } else if self.server_still_timeout() > MAX_STILL_TIMEOUT {
            self.set_server_still_timeout(MAX_STILL_TIMEOUT);
        }
    }

    /// It holds still for a moment, and once the last rider is off it forgets its home
    /// and raises its goggles.
    fn on_passenger_removed(&self, _passenger: &dyn Entity) {
        self.set_server_still_timeout(MAX_STILL_TIMEOUT);
        if !self.is_vehicle() {
            self.clear_home();
            self.play_sound(
                &sound_events::ENTITY_HAPPY_GHAST_HARNESS_GOGGLES_UP,
                GOGGLES_SOUND_VOLUME,
                GOGGLES_SOUND_PITCH,
            );
        }
    }

    /// Vanilla's matching `getQuadLeashHolderOffsets` and `getLeashOffset` only place
    /// the rendered ropes.
    fn support_quad_leash_as_holder(&self) -> bool {
        true
    }

    /// Mobs tied to it by four ropes flag it as a leash holder for a few ticks.
    fn notify_leash_holder(&self, leashable: &dyn Entity) {
        if leashable
            .as_leashable()
            .is_some_and(Leashable::support_quad_leash)
        {
            self.state.lock().leash_holder_time = LEASH_HOLDER_TIME;
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(STILL_TIMEOUT_TAG, self.server_still_timeout());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_server_still_timeout(nbt.int_value(STILL_TIMEOUT_TAG).unwrap_or(0));
    }
}

impl LivingEntity for HappyGhastEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn living_synced_data(&self) -> Option<&dyn LivingEntitySyncedData> {
        Some(&self.entity_data)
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
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_GHASTLING_HURT
        } else {
            &sound_events::ENTITY_HAPPY_GHAST_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_GHASTLING_DEATH
        } else {
            &sound_events::ENTITY_HAPPY_GHAST_DEATH
        })
    }

    fn sound_volume(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            BABY_SOUND_VOLUME
        } else {
            ADULT_SOUND_VOLUME
        }
    }

    fn voice_pitch(&self) -> f32 {
        VOICE_PITCH
    }

    fn get_age_scale(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            BABY_SCALE
        } else {
            ADULT_AGE_SCALE
        }
    }

    fn sanitize_scale(&self, scale: f32) -> f32 {
        scale.min(MAX_SCALE)
    }

    fn can_breathe_underwater(&self) -> bool {
        AgeableMob::is_baby(self) || self.entity_type.flags.can_breathe_underwater
    }

    /// Only a living adult can wear a harness.
    fn can_use_slot(&self, slot: EquipmentSlot) -> bool {
        slot != EquipmentSlot::Body || (Entity::is_alive(self) && !AgeableMob::is_baby(self))
    }

    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::Body
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.base
            .set_requires_precise_position(self.is_on_still_timeout());
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.continuous_heal();
        result
    }

    /// It flies at five thirds of its flying speed in air, water and lava alike.
    fn travel(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        let speed = self.flying_speed() as f32 * TRAVEL_SPEED_SCALE;
        self.travel_flying(entity, input, speed, speed, speed)
    }

    /// Vanilla `getRiddenInput`: strafes sideways, flies where the rider looks when
    /// moving forwards (at half speed backwards), and rises while jump is held.
    fn ridden_input(&self, controller: &Player, _self_input: DVec3) -> DVec3 {
        let input = controller.travel_input();
        let strafe = input.sideways();
        let mut forward = 0.0;
        let mut up = 0.0;
        if input.forward() != 0.0 {
            let x_rot = controller.rotation().1 * DEG_TO_RAD;
            let mut forward_look = trig::cos(x_rot);
            let mut up_look = -trig::sin(x_rot);
            if input.forward() < 0.0 {
                forward_look *= RIDDEN_BACKWARDS_SCALE;
                up_look *= RIDDEN_BACKWARDS_SCALE;
            }
            up = up_look;
            forward = forward_look;
        }
        if controller.is_jumping() {
            up += RIDDEN_JUMP_LIFT;
        }

        DVec3::new(f64::from(strafe), f64::from(up), f64::from(forward))
            * (f64::from(RIDDEN_SPEED_SCALE) * self.flying_speed())
    }

    /// Vanilla `tickRidden`: turns gradually towards the rider's yaw and takes half
    /// its pitch.
    fn tick_ridden(&self, controller: &Player, _ridden_input: DVec3) {
        let (target_yaw, target_pitch) = controller.rotation();
        let x_rot = target_pitch * RIDDEN_PITCH_SCALE;
        let mut y_rot = self.rotation().0;
        let diff = wrap_degrees(target_yaw - y_rot);
        y_rot += diff * RIDDEN_TURN_SPEED;
        self.set_rotation((y_rot, x_rot));
        let (_, old_x_rot) = self.base.old_rotation();
        self.base.set_old_rotation((y_rot, old_x_rot));
        self.set_y_body_rot(y_rot);
        self.set_y_head_rot(y_rot);
    }
}

impl AgeableMob for HappyGhastEntity {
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

    /// Vanilla `ageBoundaryReached`.
    fn age_boundary_changed(&self, baby: bool) {
        if baby {
            self.baby_ghast_setup();
        } else {
            self.adult_ghast_setup();
        }
        self.refresh_dimensions();
    }
}

impl Animal for HappyGhastEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_happy_ghast_food(item_stack)
    }

    fn can_fall_in_love(&self) -> bool {
        false
    }
}

impl Mob for HappyGhastEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn max_spawn_cluster_size(&self) -> i32 {
        MAX_SPAWN_CLUSTER_SIZE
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

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if AgeableMob::is_baby(self) {
            if let Some(world) = self.level() {
                self.living_base.brain().tick(&world, entity);
            }
            HappyGhastAi::update_activity(self);
        }
        self.check_restriction();
        Animal::custom_server_ai_step_animal(self);
    }

    fn tick_move_control(&self) {
        self.tick_happy_ghast_move_control();
    }

    fn tick_look_control(&self) {
        self.tick_happy_ghast_look_control();
    }

    fn tick_body_rotation_control(&self) {
        if self.is_vehicle() {
            let y_rot = self.rotation().0;
            self.set_y_head_rot(y_rot);
            self.set_y_body_rot(y_rot);
        }
        self.mob_tick_body_rotation_control();
    }

    fn ambient_sound_interval(&self) -> i32 {
        let interval = self.ambient_sound_interval_animal();
        if self.is_vehicle() {
            interval * RIDDEN_AMBIENT_SOUND_INTERVAL_SCALE
        } else {
            interval
        }
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_GHASTLING_AMBIENT
        } else {
            &sound_events::ENTITY_HAPPY_GHAST_AMBIENT
        })
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Babies are fed like other animals. Adults equip a held harness, then carry the
    /// player once harnessed.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if AgeableMob::is_baby(self) {
            return Animal::mob_interact_animal(self, player, hand);
        }

        let holds_item = !player.inventory.lock().get_item_in_hand(hand).is_empty();
        if holds_item {
            let result = self.interact_with_held_item(player, hand);
            if result.consumes_action() {
                return result;
            }
        }

        if self.is_wearing_body_armor() && !player.is_secondary_use_active() {
            self.do_player_ride(player);
            return InteractionResult::Success;
        }
        Animal::mob_interact_animal(self, player, hand)
    }

    fn mob_leash_elastic_distance(&self) -> f64 {
        LEASH_ELASTIC_DISTANCE
    }

    fn mob_leash_snap_distance(&self) -> f64 {
        LEASH_SNAP_DISTANCE
    }

    fn mob_on_elastic_leash_pull(&self) {
        self.check_fall_distance_accumulation();
        self.mob_base.controls().lock().move_control.set_wait();
    }
}

impl PathfinderMob for HappyGhastEntity {
    /// Air with ground right below is best, other air next, anything solid useless.
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if !level.get_block_state(pos).is_air() {
            return BLOCKED_WALK_TARGET_VALUE;
        }
        if level.get_block_state(pos.below()).is_air()
            && !level.get_block_state(pos.below().below()).is_air()
        {
            HOVER_OVER_GROUND_WALK_TARGET_VALUE
        } else {
            AIR_WALK_TARGET_VALUE
        }
    }

    fn should_stay_close_to_leash_holder(&self) -> bool {
        false
    }
}
