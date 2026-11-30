//! Vanilla `PolarBear`: a neutral bear of the frozen biomes that rises up to strike whoever
//! provokes it or comes near its cubs.
//!
//! VANILLA CLIENT-LOCAL: the standing animation, and the taller box it gives on the client,
//! and the leash offset only matter to the client.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_events;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::PolarBearEntityData;
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, TICKS_PER_SECOND,
};

use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{
    FloatGoal, FollowParentGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, PanicGoal,
    RandomLookAroundGoal, RandomStrollGoal, ResetUniversalAngerTargetGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::FoxEntity;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, DefaultEntityPush, Entity,
    EntityBase, EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, NeutralMob, PathfinderMob, PersistentAnger, SharedEntity,
    SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
use goals::{PolarBearAttackPlayersGoal, PolarBearHurtByTargetGoal, PolarBearMeleeAttackGoal};

/// Vanilla `DamageTypeTags.PANIC_CAUSES`: what makes a cub panic.
static PANIC_CAUSES: steel_utils::Identifier = DamageTypeTag::PANIC_CAUSES;
/// Vanilla `DamageTypeTags.PANIC_ENVIRONMENTAL_CAUSES`: what makes an adult panic.
static PANIC_ENVIRONMENTAL_CAUSES: steel_utils::Identifier =
    DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES;

/// Vanilla `PERSISTENT_ANGER_TIME`, `TimeUtil.rangeOfSeconds(20, 39)`: how long a bear
/// stays angry, in seconds, both ends included.
const PERSISTENT_ANGER_SECONDS_MIN: i64 = 20;
const PERSISTENT_ANGER_SECONDS_MAX: i64 = 39;
/// Vanilla `playWarningSound`: the growl repeats at most this often, in ticks.
const WARNING_SOUND_COOLDOWN: i32 = 40;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// Vanilla `getWaterSlowDown`.
const WATER_SLOW_DOWN: f32 = 0.98;
/// Vanilla `finalizeSpawn`'s `AgeableMobGroupData(1.0F)`: every later group member is a cub.
const GROUP_BABY_SPAWN_CHANCE: f32 = 1.0;

/// Vanilla `BABY_DIMENSIONS`.
const BABY_SIZE: f32 = 0.7;
const BABY_EYE_HEIGHT: f32 = 0.34375;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.625, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_SIZE,
    BABY_SIZE,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);

/// Vanilla `PolarBear.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 0;
const MELEE_PRIORITY: i32 = 1;
const PANIC_PRIORITY: i32 = 1;
const PANIC_SPEED: f64 = 2.0;
const FOLLOW_PARENT_PRIORITY: i32 = 4;
const FOLLOW_PARENT_SPEED: f64 = 1.25;
const STROLL_PRIORITY: i32 = 5;
const STROLL_SPEED: f64 = 1.0;
const LOOK_AT_PLAYER_PRIORITY: i32 = 6;
const LOOK_AT_PLAYER_DISTANCE: f64 = 6.0;
const RANDOM_LOOK_PRIORITY: i32 = 7;
const HURT_BY_PRIORITY: i32 = 1;
const PROTECT_CUBS_PRIORITY: i32 = 2;
const ANGER_TARGET_PRIORITY: i32 = 3;
const ANGER_TARGET_INTERVAL: i32 = 10;
/// Adults hunt foxes.
const FOX_TARGET_PRIORITY: i32 = 4;
const FOX_TARGET_INTERVAL: i32 = 10;
const RESET_ANGER_PRIORITY: i32 = 5;

/// Polar bear state kept outside the synced data.
struct PolarBearState {
    warning_sound_ticks: i32,
}

/// A polar bear.
#[entity_behavior(class = "PolarBear", spawn_rule)]
pub struct PolarBearEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<PolarBearEntityData>,
    persistent_anger: SyncMutex<PersistentAnger>,
    state: SyncMutex<PolarBearState>,
}

// SAFETY: The owner-scoped type key uniquely identifies PolarBearEntity.
unsafe impl DowncastType for PolarBearEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/polar_bear");
}

impl PolarBearEntity {
    /// Vanilla `PolarBear.checkPolarBearSpawnRules`: like other animals, except on lit ice
    /// in frozen oceans.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        if !level
            .biome_at(pos)
            .is_some_and(|biome| biome.has_tag(&BiomeTag::POLAR_BEARS_SPAWN_ON_ALTERNATE_BLOCKS))
        {
            return <Self as Animal>::check_animal_spawn_rules(
                entity_type,
                level,
                spawn_reason,
                pos,
                random,
            );
        }
        <Self as Animal>::is_bright_enough_to_spawn(level, pos)
            && level
                .get_block_state(pos.below())
                .get_block()
                .has_tag(&BlockTag::POLAR_BEARS_SPAWNABLE_ON_ALTERNATE)
    };

    /// Creates a new polar bear.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved polar bear.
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
        let mut entity_data = PolarBearEntityData::new();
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
            state: SyncMutex::new(PolarBearState {
                warning_sound_ticks: 0,
            }),
        }
    }

    fn register_goals(mob_base: &MobBase) {
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
            goal_selector.add_goal(MELEE_PRIORITY, PolarBearMeleeAttackGoal::new());
            goal_selector.add_goal(
                PANIC_PRIORITY,
                PanicGoal::with_panic_causes(PANIC_SPEED, Self::panic_causes),
            );
            goal_selector.add_goal(
                FOLLOW_PARENT_PRIORITY,
                FollowParentGoal::new(FOLLOW_PARENT_SPEED),
            );
            goal_selector.add_goal(STROLL_PRIORITY, RandomStrollGoal::new(STROLL_SPEED));
            goal_selector.add_goal(
                LOOK_AT_PLAYER_PRIORITY,
                LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
            );
            goal_selector.add_goal(RANDOM_LOOK_PRIORITY, RandomLookAroundGoal::new());
        }
        let mut target_selector = mob_base.target_selector().lock();
        target_selector.add_goal(HURT_BY_PRIORITY, PolarBearHurtByTargetGoal::new());
        target_selector.add_goal(PROTECT_CUBS_PRIORITY, PolarBearAttackPlayersGoal::new());
        target_selector.add_goal(
            ANGER_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                ANGER_TARGET_INTERVAL,
                true,
                false,
                |target, world, bear| {
                    bear.and_then(Entity::as_neutral_mob)
                        .is_some_and(|bear| bear.is_angry_at(target, world))
                },
            ),
        );
        target_selector.add_goal(
            FOX_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new_with_targeter_selector(
                FOX_TARGET_INTERVAL,
                true,
                true,
                |target, _, bear| {
                    target.downcast_ref::<FoxEntity>().is_some()
                        && bear.is_some_and(|bear| !bear.is_baby())
                },
            ),
        );
        target_selector.add_goal(
            RESET_ANGER_PRIORITY,
            ResetUniversalAngerTargetGoal::new(false),
        );
    }

    /// Cubs panic from any panic-causing damage, adults only from the environment's.
    fn panic_causes(mob: &dyn PathfinderMob) -> &'static steel_utils::Identifier {
        if mob.is_baby() {
            &PANIC_CAUSES
        } else {
            &PANIC_ENVIRONMENTAL_CAUSES
        }
    }

    /// Whether the bear stands on its hind legs, about to strike.
    #[must_use]
    pub fn is_standing(&self) -> bool {
        *self.entity_data.lock().standing.get()
    }

    /// Stands the bear up or down.
    pub fn set_standing(&self, standing: bool) {
        self.entity_data.lock().standing.set(standing);
    }

    /// Growls, at most once every [`WARNING_SOUND_COOLDOWN`] ticks.
    fn play_warning_sound(&self) {
        {
            let mut state = self.state.lock();
            if state.warning_sound_ticks > 0 {
                return;
            }
            state.warning_sound_ticks = WARNING_SOUND_COOLDOWN;
        }
        self.make_sound(Some(&sound_events::ENTITY_POLAR_BEAR_WARNING));
    }

    /// The end of vanilla `PolarBear.tick`.
    fn tick_warning_and_anger(&self) {
        {
            let mut state = self.state.lock();
            if state.warning_sound_ticks > 0 {
                state.warning_sound_ticks -= 1;
            }
        }
        if let Some(world) = self.level() {
            self.update_persistent_anger(&world, true);
        }
    }
}

impl DefaultEntityPush for PolarBearEntity {}

impl Entity for PolarBearEntity {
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
        self.tick_warning_and_anger();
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

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_POLAR_BEAR_STEP,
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
        self.add_persistent_anger_save_data(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.read_persistent_anger_save_data(nbt);
    }
}

impl LivingEntity for PolarBearEntity {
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
        Some(&sound_events::ENTITY_POLAR_BEAR_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_POLAR_BEAR_DEATH)
    }

    fn get_water_slow_down(&self) -> f32 {
        WATER_SLOW_DOWN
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

impl AgeableMob for PolarBearEntity {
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

/// Vanilla `PolarBear.isFood` is always false: polar bears cannot be bred.
impl Animal for PolarBearEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }
}

impl Mob for PolarBearEntity {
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

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_POLAR_BEAR_AMBIENT_BABY
        } else {
            &sound_events::ENTITY_POLAR_BEAR_AMBIENT
        })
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

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for PolarBearEntity {}

impl NeutralMob for PolarBearEntity {
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger> {
        &self.persistent_anger
    }

    fn start_persistent_anger_timer(&self) {
        let ticks_per_second = i64::from(TICKS_PER_SECOND);
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_SECONDS_MIN * ticks_per_second
                ..=PERSISTENT_ANGER_SECONDS_MAX * ticks_per_second,
        ));
    }
}
