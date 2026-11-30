//! Vanilla `AxolotlAi`.

use steel_registry::fluid::FluidStateExt as _;
use steel_registry::vanilla_entities;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_utils::value_providers::UniformIntProvider;

use super::AxolotlEntity;
use super::play_dead::{PlayDead, ValidatePlayDead};
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, BabyFollowAdult, BehaviorBuilder, BehaviorContext, BehaviorControl,
    BehaviorUtils, CountDownCooldownTicks, EraseMemoryIf, FollowTemptation, GateBehavior,
    LookAtTargetSink, MeleeAttack, MoveToTargetSink, OrderPolicy, RandomStroll, RunningPolicy,
    SetEntityLookTargetSometimes, SetWalkTargetFromAttackTargetIfTargetOutOfReach,
    SetWalkTargetFromLookTarget, StartAttacking, StopAttackingIfTargetInvalid, TryFindLiquid,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{Entity, LivingEntity};
use crate::fluid::get_fluid_state_from_block;

/// Vanilla `AxolotlAi.ADULT_FOLLOW_RANGE`, in blocks.
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5,
    max_inclusive: 16,
};
const SPEED_MULTIPLIER_WHEN_MAKING_LOVE: f32 = 0.2;
const SPEED_MULTIPLIER_ON_LAND: f32 = 0.15;
const SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER: f32 = 0.5;
const SPEED_MULTIPLIER_WHEN_CHASING_IN_WATER: f32 = 0.6;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT_IN_WATER: f32 = 0.6;
/// Vanilla `updateActivity`: an axolotl rests this long after a hunt, in ticks.
const HUNTING_COOLDOWN_TICKS: i64 = 2400;
const MAKE_LOVE_CLOSE_ENOUGH_DISTANCE: i32 = 2;
const MELEE_ATTACK_COOLDOWN: i32 = 20;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const FIND_WATER_RANGE: i32 = 6;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const CORE_FIRST_PRIORITY: i32 = 0;
const FIGHT_FIRST_PRIORITY: i32 = 0;
const PLAY_DEAD_PRIORITY: i32 = 0;
const PLAY_DEAD_BREEDING_PRIORITY: i32 = 1;
const IDLE_LOOK_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 1;
const IDLE_FOLLOW_PRIORITY: i32 = 2;
const IDLE_ATTACK_PRIORITY: i32 = 3;
const IDLE_FIND_WATER_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
const FOLLOW_TEMPTATION_WEIGHT: i32 = 1;
const FOLLOW_ADULT_WEIGHT: i32 = 1;
const SWIM_WEIGHT: i32 = 2;
const STROLL_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 3;
const STAY_IN_WATER_WEIGHT: i32 = 5;
const STAY_ON_GROUND_WEIGHT: i32 = 5;

/// The axolotl's brain activities (vanilla `AxolotlAi`).
pub(super) struct AxolotlAi;

type Boxed = Box<dyn BehaviorControl<AxolotlEntity>>;

impl AxolotlAi {
    /// Vanilla `AxolotlAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<AxolotlEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
            Self::play_dead_activity(),
        ]
    }

    fn play_dead_activity() -> ActivityData<AxolotlEntity> {
        ActivityData::from_priority_pairs(
            Activity::PLAY_DEAD,
            vec![
                (PLAY_DEAD_PRIORITY, Box::new(PlayDead::new()) as Boxed),
                (
                    PLAY_DEAD_BREEDING_PRIORITY,
                    Box::new(EraseMemoryIf::create(
                        |axolotl: &AxolotlEntity| BehaviorUtils::is_breeding(axolotl),
                        &memory::PLAY_DEAD_TICKS,
                    )),
                ),
            ],
            vec![(memory::PLAY_DEAD_TICKS.key(), MemoryStatus::ValuePresent)],
            vec![memory::PLAY_DEAD_TICKS.key()],
        )
    }

    fn fight_activity() -> ActivityData<AxolotlEntity> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            FIGHT_FIRST_PRIORITY,
            vec![
                Box::new(StopAttackingIfTargetInvalid::create_with_callback(
                    |_: &BehaviorContext<'_, AxolotlEntity>, _| false,
                    |ctx: &BehaviorContext<'_, AxolotlEntity>, target| {
                        AxolotlEntity::on_stop_attacking(ctx.world, ctx.body, target);
                    },
                    true,
                )),
                Box::new(
                    SetWalkTargetFromAttackTargetIfTargetOutOfReach::create_with(
                        Self::speed_modifier_chasing,
                    ),
                ),
                Box::new(MeleeAttack::create(|_| true, MELEE_ATTACK_COOLDOWN)),
                Box::new(EraseMemoryIf::create(
                    |axolotl: &AxolotlEntity| BehaviorUtils::is_breeding(axolotl),
                    &memory::ATTACK_TARGET,
                )),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    fn core_activity() -> ActivityData<AxolotlEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(ValidatePlayDead::create()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    /// Vanilla's idle `RunOne`: follow a tempting player or, as a baby, an adult.
    fn follow_behaviors() -> Vec<(Boxed, i32)> {
        vec![
            (
                Box::new(FollowTemptation::new(Self::speed_modifier)),
                FOLLOW_TEMPTATION_WEIGHT,
            ),
            (
                Box::new(BabyFollowAdult::create_following(
                    ADULT_FOLLOW_RANGE,
                    Self::speed_modifier_following_adult,
                    &memory::NEAREST_VISIBLE_ADULT,
                    false,
                )),
                FOLLOW_ADULT_WEIGHT,
            ),
        ]
    }

    /// Vanilla's idle wander gate: swim, stroll, walk to what it looks at or stay put.
    fn wander_behaviors() -> Vec<(Boxed, i32)> {
        vec![
            (
                Box::new(RandomStroll::swim(SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER)),
                SWIM_WEIGHT,
            ),
            (
                Box::new(RandomStroll::stroll_from_water(
                    SPEED_MULTIPLIER_ON_LAND,
                    false,
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create_if(
                    Self::can_set_walk_target_from_look_target,
                    Self::speed_modifier,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if(|axolotl: &AxolotlEntity| {
                    axolotl.is_in_water()
                })),
                STAY_IN_WATER_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if(|axolotl: &AxolotlEntity| {
                    axolotl.on_ground()
                })),
                STAY_ON_GROUND_WEIGHT,
            ),
        ]
    }

    fn idle_activity() -> ActivityData<AxolotlEntity> {
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    IDLE_LOOK_PRIORITY,
                    Box::new(SetEntityLookTargetSometimes::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_TARGET_MAX_DISTANCE,
                        LOOK_INTERVAL_MIN,
                        LOOK_INTERVAL_MAX,
                    )),
                ),
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::with_speed(
                        &vanilla_entities::AXOLOTL,
                        SPEED_MULTIPLIER_WHEN_MAKING_LOVE,
                        MAKE_LOVE_CLOSE_ENOUGH_DISTANCE,
                    )),
                ),
                (
                    IDLE_FOLLOW_PRIORITY,
                    Box::new(GateBehavior::run_one(Self::follow_behaviors())),
                ),
                (
                    IDLE_ATTACK_PRIORITY,
                    Box::new(StartAttacking::create(
                        |_: &BehaviorContext<'_, AxolotlEntity>| true,
                        |ctx: &BehaviorContext<'_, AxolotlEntity>| {
                            Self::find_nearest_valid_attack_target(ctx.body)
                        },
                    )),
                ),
                (
                    IDLE_FIND_WATER_PRIORITY,
                    Box::new(TryFindLiquid::create(
                        FIND_WATER_RANGE,
                        SPEED_MULTIPLIER_ON_LAND,
                        FluidTag::AXOLOTL_TRIES_TO_FIND,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::new(
                        vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
                        Vec::new(),
                        OrderPolicy::Ordered,
                        RunningPolicy::TryAll,
                        Self::wander_behaviors(),
                    )),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// Whether the body looks at a spot that is as wet as where it is.
    fn can_set_walk_target_from_look_target(body: &AxolotlEntity) -> bool {
        let Some(world) = body.level() else {
            return false;
        };
        body.living_base()
            .brain()
            .get_memory(&memory::LOOK_TARGET)
            .is_some_and(|look_target| {
                let pos = look_target.current_block_position();
                get_fluid_state_from_block(world.get_block_state(pos)).is_water()
                    == body.is_in_water()
            })
    }

    /// Vanilla `AxolotlAi.updateActivity`: an axolotl that stops fighting rests from
    /// hunting.
    pub(super) fn update_activity(body: &AxolotlEntity) {
        let brain = body.living_base().brain();
        let old_activity = brain.active_non_core_activity();
        if old_activity == Some(Activity::PLAY_DEAD) {
            return;
        }
        brain.set_active_activity_to_first_valid(&[
            Activity::PLAY_DEAD,
            Activity::FIGHT,
            Activity::IDLE,
        ]);
        if old_activity == Some(Activity::FIGHT)
            && brain.active_non_core_activity() != Some(Activity::FIGHT)
        {
            brain.set_memory_with_expiry(
                &memory::HAS_HUNTING_COOLDOWN,
                true,
                HUNTING_COOLDOWN_TICKS,
            );
        }
    }

    fn speed_modifier_chasing(body: &AxolotlEntity) -> f32 {
        if body.is_in_water() {
            SPEED_MULTIPLIER_WHEN_CHASING_IN_WATER
        } else {
            SPEED_MULTIPLIER_ON_LAND
        }
    }

    fn speed_modifier_following_adult(body: &AxolotlEntity) -> f32 {
        if body.is_in_water() {
            SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT_IN_WATER
        } else {
            SPEED_MULTIPLIER_ON_LAND
        }
    }

    fn speed_modifier(body: &AxolotlEntity) -> f32 {
        if body.is_in_water() {
            SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER
        } else {
            SPEED_MULTIPLIER_ON_LAND
        }
    }

    /// Axolotls leave prey alone while breeding.
    fn find_nearest_valid_attack_target(
        body: &AxolotlEntity,
    ) -> Option<memory::LivingEntityHandle> {
        if BehaviorUtils::is_breeding(body) {
            return None;
        }
        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_ATTACKABLE)
    }
}
