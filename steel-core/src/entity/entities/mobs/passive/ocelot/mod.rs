//! Vanilla `Ocelot`: a shy jungle cat that hunts chickens and baby turtles and comes to
//! trust players who feed it fish.
//!
//! VANILLA CLIENT-LOCAL: the trust hearts and smoke (entity events 41 and 40) and the leash
//! offset only matter to the client.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::OcelotEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_blocks};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random as _;
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::goal::{
    BreedGoal, FloatGoal, GoalId, LeapAtTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal,
    OcelotAttackGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ChickenEntity, TurtleEntity};
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, DefaultEntityPush, Entity,
    EntityBase, EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    aabb_contains_any_liquid, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
use goals::{OcelotAvoidEntityGoal, OcelotTemptGoal};

const TRUSTING_TAG: &str = "Trusting";
/// Vanilla `checkOcelotSpawnRules`: one spawn attempt in this many fails.
const SPAWN_FAIL_CHANCE: i32 = 3;
/// Vanilla `mobInteract`: one fish in this many wins an ocelot's trust...
const TRUST_CHANCE: i32 = 3;
/// ...fed from within this distance, squared.
const TAMING_DISTANCE_SQR: f64 = 9.0;
/// Vanilla `removeWhenFarAway`: an untrusting ocelot older than this many ticks may
/// despawn.
const DESPAWN_AGE: i32 = 2400;
/// Vanilla `getAmbientSoundInterval`.
const AMBIENT_SOUND_INTERVAL: i32 = 900;
/// Vanilla `finalizeSpawn`'s `AgeableMobGroupData(1.0F)`: every later group member is a
/// kitten.
const GROUP_BABY_SPAWN_CHANCE: f32 = 1.0;
/// Vanilla `CROUCH_SPEED_MOD` and `SPRINT_SPEED_MOD`: an ocelot moving at these speeds
/// crouches or sprints.
const CROUCH_SPEED: f64 = 0.6;
const SPRINT_SPEED: f64 = 1.33;

/// Vanilla `BABY_DIMENSIONS`.
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.3125, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    0.3,
    0.35,
    0.34375,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);

/// Vanilla `Ocelot.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 1;
const TEMPT_PRIORITY: i32 = 3;
const AVOID_PLAYERS_PRIORITY: i32 = 4;
const LEAP_PRIORITY: i32 = 7;
const LEAP_HEIGHT: f32 = 0.3;
const ATTACK_PRIORITY: i32 = 8;
const BREED_PRIORITY: i32 = 9;
/// Vanilla `WALK_SPEED_MOD`.
const WALK_SPEED: f64 = 0.8;
const STROLL_PRIORITY: i32 = 10;
/// Vanilla's `1.0000001E-5F`: ocelots almost always stroll on land.
const STROLL_WATER_PROBABILITY: f32 = 1.000_000_1e-5;
const LOOK_AT_PLAYER_PRIORITY: i32 = 11;
const LOOK_AT_PLAYER_DISTANCE: f64 = 10.0;
const PREY_TARGET_PRIORITY: i32 = 1;
const TURTLE_TARGET_INTERVAL: i32 = 10;

/// Ocelot state kept outside the synced data.
struct OcelotState {
    /// Whether the tempt goal runs (vanilla `temptGoal.isRunning()`).
    tempted: bool,
    /// Vanilla `ocelotAvoidPlayersGoal`, registered while the ocelot is wary.
    avoid_players_goal: Option<GoalId>,
}

/// An ocelot.
#[entity_behavior(class = "Ocelot", spawn_rule)]
pub struct OcelotEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<OcelotEntityData>,
    state: SyncMutex<OcelotState>,
}

// SAFETY: The owner-scoped type key uniquely identifies OcelotEntity.
unsafe impl DowncastType for OcelotEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ocelot");
}

impl OcelotEntity {
    /// Vanilla `Ocelot.checkOcelotSpawnRules`: two attempts in three pass; where is left to
    /// [`Mob::check_spawn_obstruction`].
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, _level, _spawn_reason, _pos, random| {
        random.next_i32_bounded(SPAWN_FAIL_CHANCE) != 0
    };

    /// Creates a new ocelot.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved ocelot.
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
        let mut entity_data = OcelotEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let ocelot = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(OcelotState {
                tempted: false,
                avoid_players_goal: None,
            }),
        };
        ocelot.reassess_trusting_goals();
        ocelot
    }

    fn register_goals(mob_base: &MobBase) {
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
            goal_selector.add_goal(TEMPT_PRIORITY, OcelotTemptGoal::new());
            goal_selector.add_goal(LEAP_PRIORITY, LeapAtTargetGoal::new(LEAP_HEIGHT));
            goal_selector.add_goal(ATTACK_PRIORITY, OcelotAttackGoal::new());
            goal_selector.add_goal(BREED_PRIORITY, BreedGoal::new(WALK_SPEED));
            goal_selector.add_goal(
                STROLL_PRIORITY,
                WaterAvoidingRandomStrollGoal::with_probability(
                    WALK_SPEED,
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
            PREY_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new(false, |target, _| {
                target.downcast_ref::<ChickenEntity>().is_some()
            }),
        );
        target_selector.add_goal(
            PREY_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new_with_interval(
                TURTLE_TARGET_INTERVAL,
                false,
                false,
                |target, _| TurtleEntity::is_baby_on_land(target),
            ),
        );
    }

    /// Vanilla `reassessTrustingGoals`: a wary ocelot avoids players; the goal is
    /// re-registered, last, whenever trust changes.
    fn reassess_trusting_goals(&self) {
        let mut goal_selector = self.mob_base.goal_selector().lock();
        let mut state = self.state.lock();
        if let Some(goal) = state.avoid_players_goal.take() {
            goal_selector.remove_goal(self, goal);
        }
        if !self.is_trusting() {
            state.avoid_players_goal =
                Some(goal_selector.add_goal(AVOID_PLAYERS_PRIORITY, OcelotAvoidEntityGoal::new()));
        }
    }

    /// Whether this ocelot trusts players.
    #[must_use]
    pub fn is_trusting(&self) -> bool {
        *self.entity_data.lock().trusting.get()
    }

    /// Makes this ocelot trust players, or not.
    pub fn set_trusting(&self, trusting: bool) {
        self.entity_data.lock().trusting.set(trusting);
        self.reassess_trusting_goals();
    }

    /// Whether fish tempt this ocelot right now.
    pub(crate) fn is_tempted(&self) -> bool {
        self.state.lock().tempted
    }

    fn set_tempted(&self, tempted: bool) {
        self.state.lock().tempted = tempted;
    }

    fn is_ocelot_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::OCELOT_FOOD)
    }

    /// Vanilla `customServerAiStep`: an ocelot crouches while it creeps and sprints when it
    /// dashes.
    fn update_gait(&self) {
        let move_control = self.mob_base.controls().lock().move_control;
        let speed = (move_control.operation() == MoveControlOperation::MoveTo)
            .then(|| move_control.speed_modifier());
        let (pose, sprinting) = match speed {
            Some(speed) if speed == CROUCH_SPEED => (EntityPose::Sneaking, false),
            Some(speed) if speed == SPRINT_SPEED => (EntityPose::Standing, true),
            _ => (EntityPose::Standing, false),
        };
        self.set_pose(pose);
        self.set_sprinting(sprinting);
    }
}

impl DefaultEntityPush for OcelotEntity {}

impl Entity for OcelotEntity {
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
        nbt.insert(TRUSTING_TAG, i8::from(self.is_trusting()));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_trusting(nbt.byte_value(TRUSTING_TAG).is_some_and(|value| value != 0));
    }
}

impl LivingEntity for OcelotEntity {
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
        Some(&sound_events::ENTITY_OCELOT_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_OCELOT_DEATH)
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

impl AgeableMob for OcelotEntity {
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

impl Animal for OcelotEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_ocelot_food(item_stack)
    }
}

impl Mob for OcelotEntity {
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

    /// Vanilla `Ocelot.customServerAiStep` replaces `Animal`'s without calling it; the love
    /// reset it skips also runs in `Animal.aiStep`.
    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        self.update_gait();
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_OCELOT_AMBIENT)
    }

    fn ambient_sound_interval(&self) -> i32 {
        AMBIENT_SOUND_INTERVAL
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        !self.is_trusting() && self.tick_count() > DESPAWN_AGE
    }

    /// Vanilla `Ocelot.checkSpawnObstruction`: room to stand, out of liquid, at or above
    /// sea level on grass or leaves.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        if !level.is_unobstructed(self) || aabb_contains_any_liquid(level, self.bounding_box()) {
            return false;
        }
        let pos = self.block_position();
        if pos.y() < level.sea_level() {
            return false;
        }
        let below = level.get_block_state(pos.below()).get_block();
        below == &vanilla_blocks::GRASS_BLOCK || below.has_tag(&BlockTag::LEAVES)
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = group_data.unwrap_or(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_baby_spawn_chance(GROUP_BABY_SPAWN_CHANCE),
        ));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, Some(group_data))
    }

    /// Vanilla `Ocelot.mobInteract`: fish offered up close to a tempted, wary ocelot may
    /// win its trust; otherwise ocelots are fed like any animal.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let is_fish = {
            let inventory = player.inventory.lock();
            self.is_food(inventory.get_item_in_hand(hand))
        };
        if !self.is_tempted()
            || self.is_trusting()
            || !is_fish
            || player.position().distance_squared(self.position()) >= TAMING_DISTANCE_SQR
        {
            return Animal::mob_interact_animal(self, player, hand);
        }
        Mob::use_player_item(self, player, hand);
        if rand::random_range(0..TRUST_CHANCE) == 0 {
            self.set_trusting(true);
            self.broadcast_entity_event(EntityStatus::TrustingSucceeded);
        } else {
            self.broadcast_entity_event(EntityStatus::TrustingFailed);
        }
        InteractionResult::Success
    }
}

impl PathfinderMob for OcelotEntity {}
