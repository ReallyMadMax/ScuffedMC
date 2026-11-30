//! Vanilla `Zoglin`: a zombified hoglin that attacks almost anything.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ZoglinEntityData;
use steel_registry::{sound_events, vanilla_attributes, vanilla_entities};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use super::hoglin::base;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, DoNothing, GateBehavior,
    LookAtTargetSink, MeleeAttack, MoveToTargetSink, RandomStroll, SetEntityLookTargetSometimes,
    SetWalkTargetFromAttackTargetIfTargetOutOfReach, SetWalkTargetFromLookTarget, StartAttacking,
    StopAttackingIfTargetInvalid,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::ai::brain::sensing::{SensorType, is_entity_attackable};
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster, PathfinderMob,
    SharedEntity, SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
const IS_BABY_TAG: &str = "IsBaby";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.4;
const CHASE_SPEED_MODIFIER: f32 = 1.0;
/// Vanilla `hurtServer`: a new attacker this much further than the current target is
/// ignored.
const RETALIATE_MUCH_FURTHER: f64 = 4.0;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_DISTANCE: f32 = 8.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH: i32 = 3;
const STROLL_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const DO_NOTHING_WEIGHT: i32 = 1;
const DO_NOTHING_MIN: i32 = 30;
const DO_NOTHING_MAX: i32 = 60;
const CORE_PRIORITY: i32 = 0;
const ACTIVITY_PRIORITY: i32 = 10;

static BRAIN_SENSORS: [SensorType<ZoglinEntity>; 2] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
];
static BRAIN_PROVIDER: BrainProvider<ZoglinEntity> =
    BrainProvider::new(&BRAIN_SENSORS, ZoglinEntity::activities);

type Boxed = Box<dyn BehaviorControl<ZoglinEntity>>;

/// A zoglin.
#[entity_behavior(class = "Zoglin", spawn_rule)]
pub struct ZoglinEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<ZoglinEntityData>,
    attack_animation_remaining_ticks: SyncMutex<i32>,
}

// SAFETY: The owner-scoped type key uniquely identifies ZoglinEntity.
unsafe impl DowncastType for ZoglinEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zoglin");
}

impl ZoglinEntity {
    /// Vanilla `SpawnPlacements`: `Monster.checkAnyLightMonsterSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_any_light_monster_spawn_rules;

    /// Creates a new zoglin.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved zoglin.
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
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = ZoglinEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let zoglin = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            attack_animation_remaining_ticks: SyncMutex::new(0),
        };
        BRAIN_PROVIDER.make_brain(zoglin.living_base.brain());
        zoglin
    }

    /// Vanilla `getActivities`.
    fn activities() -> Vec<ActivityData<Self>> {
        vec![
            ActivityData::create(
                Activity::CORE,
                CORE_PRIORITY,
                vec![
                    Box::new(LookAtTargetSink::new(
                        LOOK_AT_TARGET_MIN_DURATION,
                        LOOK_AT_TARGET_MAX_DURATION,
                    )),
                    Box::new(MoveToTargetSink::new()),
                ],
            ),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    fn idle_activity() -> ActivityData<Self> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                STROLL_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH,
                )),
                WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(DO_NOTHING_MIN, DO_NOTHING_MAX)),
                DO_NOTHING_WEIGHT,
            ),
        ];
        ActivityData::create(
            Activity::IDLE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(StartAttacking::create(
                    |_: &BehaviorContext<'_, Self>| true,
                    |ctx: &BehaviorContext<'_, Self>| Self::find_nearest_valid_attack_target(ctx),
                )),
                Box::new(SetEntityLookTargetSometimes::create(
                    LOOK_DISTANCE,
                    LOOK_INTERVAL_MIN,
                    LOOK_INTERVAL_MAX,
                )),
                Box::new(GateBehavior::run_one(wander)),
            ],
        )
    }

    fn fight_activity() -> ActivityData<Self> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    CHASE_SPEED_MODIFIER,
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::is_adult,
                    MeleeAttack::create(|_| true, base::ATTACK_INTERVAL),
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    |zoglin: &Self| zoglin.is_baby(),
                    MeleeAttack::create(|_| true, base::BABY_ATTACK_INTERVAL),
                )),
                Box::new(StopAttackingIfTargetInvalid::create(|_, _| false)),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    /// Vanilla `findNearestValidAttackTarget`: anything attackable in sight but zoglins and
    /// creepers.
    fn find_nearest_valid_attack_target(
        ctx: &BehaviorContext<'_, Self>,
    ) -> Option<LivingEntityHandle> {
        let visible = ctx
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)?;
        visible.find_closest(ctx.body, |target| {
            let target_type = target.entity_type();
            target_type != &vanilla_entities::ZOGLIN
                && target_type != &vanilla_entities::CREEPER
                && target
                    .living()
                    .is_some_and(|living| is_entity_attackable(ctx.world, ctx.body, living))
        })
    }

    /// Vanilla `isAdult`.
    #[must_use]
    pub fn is_adult(&self) -> bool {
        !self.is_baby()
    }

    /// Vanilla `getAttackAnimationRemainingTicks`.
    #[must_use]
    pub fn attack_animation_remaining_ticks(&self) -> i32 {
        *self.attack_animation_remaining_ticks.lock()
    }

    fn set_attack_target(&self, target: &SharedEntity) {
        let Some(handle) = LivingEntityHandle::new(SharedEntity::clone(target)) else {
            return;
        };
        let brain = self.living_base.brain();
        brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        brain.set_memory_with_expiry(&memory::ATTACK_TARGET, handle, base::ATTACK_DURATION);
    }

    /// Vanilla `updateActivity`: growls on starting a fight.
    fn update_activity(&self) {
        let brain = self.living_base.brain();
        let old_activity = brain.active_non_core_activity();
        brain.set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
        let new_activity = brain.active_non_core_activity();
        if new_activity == Some(Activity::FIGHT) && old_activity != Some(Activity::FIGHT) {
            self.make_sound(Some(&sound_events::ENTITY_ZOGLIN_ANGRY));
        }
        self.set_aggressive(brain.has_memory_value(&memory::ATTACK_TARGET));
    }
}

impl DefaultEntityPush for ZoglinEntity {}

impl Entity for ZoglinEntity {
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
        if self.is_baby() {
            base::BABY_DIMENSIONS.scale(scale)
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_ZOGLIN_STEP, STEP_VOLUME, STEP_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert(IS_BABY_TAG, self.is_baby());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_baby(nbt.byte_value(IS_BABY_TAG).is_some_and(|value| value != 0));
    }
}

impl LivingEntity for ZoglinEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    /// Vanilla `isBaby`: the zoglin's own synced flag.
    fn is_baby(&self) -> bool {
        *self.entity_data.lock().baby.get()
    }

    /// Vanilla `hurtServer`: it turns on whatever hurts it, unless that is much further
    /// than its current target.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let was_hurt = self.default_hurt_server(world, source, amount);
        if !was_hurt {
            return false;
        }
        if let Some(attacker) = source.causing_entity()
            && let Some(living) = attacker.as_living_entity()
            && Mob::can_attack(self, living)
            && !BehaviorUtils::is_other_target_much_further_away_than_current_attack_target(
                self,
                attacker.as_ref(),
                RETALIATE_MUCH_FURTHER,
            )
        {
            self.set_attack_target(attacker);
        }
        true
    }

    fn blocked_by_item(
        &self,
        defender: &dyn LivingEntity,
        _source: &DamageSource,
        _damage: f32,
        _fully_blocked: bool,
    ) {
        if !self.is_baby() {
            base::throw_target(self, defender);
        }
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOGLIN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOGLIN_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        {
            let mut ticks = self.attack_animation_remaining_ticks.lock();
            if *ticks > 0 {
                *ticks -= 1;
            }
        }
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for ZoglinEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `setBaby`: babies barely hurt.
    fn set_baby(&self, baby: bool) {
        self.entity_data.lock().baby.set(baby);
        self.refresh_dimensions();
        if baby {
            self.attributes()
                .lock()
                .set_base_value(vanilla_attributes::ATTACK_DAMAGE, base::BABY_ATTACK_DAMAGE);
        }
    }

    /// Vanilla `getTarget`: the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()))
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        self.update_activity();
    }

    /// Vanilla `doHurtTarget`: a hoglin's toss.
    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        if target.as_living_entity().is_none() {
            return false;
        }
        *self.attack_animation_remaining_ticks.lock() = base::ATTACK_ANIMATION_DURATION;
        self.broadcast_entity_event(EntityStatus::StartAttacking);
        self.make_sound(Some(&sound_events::ENTITY_ZOGLIN_ATTACK));
        base::hurt_and_throw_target(world, self, entity, target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(
            if self
                .living_base
                .brain()
                .has_memory_value(&memory::ATTACK_TARGET)
            {
                &sound_events::ENTITY_ZOGLIN_ANGRY
            } else {
                &sound_events::ENTITY_ZOGLIN_AMBIENT
            },
        )
    }

    fn mob_can_be_leashed(&self) -> bool {
        true
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if rand::random::<f32>() < base::PROBABILITY_OF_SPAWNING_AS_BABY {
            self.set_baby(true);
        }
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }
}

impl Monster for ZoglinEntity {}

impl PathfinderMob for ZoglinEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        self.get_walk_target_value_monster(pos, level)
    }
}
