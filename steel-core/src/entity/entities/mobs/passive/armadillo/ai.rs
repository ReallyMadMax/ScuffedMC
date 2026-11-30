//! Vanilla `ArmadilloAi`.

use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entities;
use steel_utils::value_providers::UniformIntProvider;

use super::ArmadilloEntity;
use super::ball_up::ArmadilloBallUp;
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, BehaviorBuilder, BehaviorContext,
    BehaviorControl, CountDownCooldownTicks, DoNothing, FollowTemptation, GateBehavior,
    LookAtTargetSink, MoveToTargetSink, OrderPolicy, RandomLookAround, RandomStroll, RunningPolicy,
    SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, Swim, absent,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{AgeableMob, LivingEntity as _};

const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_MAKING_LOVE: f32 = 1.0;
/// Vanilla `DEFAULT_CLOSE_ENOUGH_DIST`: a tempted adult stops this close, in blocks.
const DEFAULT_CLOSE_ENOUGH_DIST: f64 = 2.0;
/// Vanilla `BABY_CLOSE_ENOUGH_DIST`: a tempted baby stops this close, in blocks.
const BABY_CLOSE_ENOUGH_DIST: f64 = 1.0;
/// Vanilla `ArmadilloAi.ADULT_FOLLOW_RANGE`, in blocks.
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5,
    max_inclusive: 16,
};
/// Vanilla `Swim(0.8F)`: the chance to jump each tick while swimming.
const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
/// Vanilla `AnimalMakeLove(ARMADILLO, 1.0F, 1)`: partners walk this close, in blocks.
const MAKE_LOVE_CLOSE_ENOUGH_DISTANCE: i32 = 1;
/// Vanilla `RandomLookAround(UniformInt.of(150, 250), 30.0F, 0.0F, 0.0F)`.
const RANDOM_LOOK_INTERVAL: UniformIntProvider = UniformIntProvider {
    min_inclusive: 150,
    max_inclusive: 250,
};
const RANDOM_LOOK_MAX_YAW: f32 = 30.0;
const RANDOM_LOOK_MIN_PITCH: f32 = 0.0;
const RANDOM_LOOK_MAX_PITCH: f32 = 0.0;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const IDLE_MIN_DURATION: i32 = 30;
const IDLE_MAX_DURATION: i32 = 60;
const CORE_FIRST_PRIORITY: i32 = 0;
const SCARED_FIRST_PRIORITY: i32 = 0;
const IDLE_LOOK_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 1;
const IDLE_FOLLOW_PRIORITY: i32 = 2;
const IDLE_LOOK_AROUND_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
/// Every idle `RunOne` choice weighs the same.
const EQUAL_WEIGHT: i32 = 1;

type Boxed = Box<dyn BehaviorControl<ArmadilloEntity>>;

/// The armadillo's brain activities (vanilla `ArmadilloAi`).
pub(super) struct ArmadilloAi;

impl ArmadilloAi {
    /// Vanilla `ArmadilloAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<ArmadilloEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::scared_activity(),
        ]
    }

    fn core_activity() -> ActivityData<ArmadilloEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_CHANCE)),
                // Vanilla `ArmadilloPanic`: environmental harm unrolls the armadillo to flee.
                Box::new(
                    AnimalPanic::with_panic_causes(
                        SPEED_MULTIPLIER_WHEN_PANICKING,
                        DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES,
                    )
                    .before_start(
                        |ctx: &BehaviorContext<'_, ArmadilloEntity>| {
                            ctx.body.roll_out();
                        },
                    ),
                ),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                // Vanilla's anonymous `MoveToTargetSink`: a rolled-up armadillo stays put.
                Box::new(
                    MoveToTargetSink::new()
                        .only_start_if(|armadillo: &ArmadilloEntity| !armadillo.is_scared()),
                ),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(&memory::GAZE_COOLDOWN_TICKS)),
                Box::new(Self::rolling_out()),
            ],
        )
    }

    /// Vanilla `ARMADILLO_ROLLING_OUT`: once the danger is forgotten, a curled-up
    /// armadillo stands up.
    fn rolling_out() -> impl BehaviorControl<ArmadilloEntity> {
        BehaviorBuilder::create(
            (absent(&memory::DANGER_DETECTED_RECENTLY),),
            |ctx: &BehaviorContext<'_, ArmadilloEntity>, _| {
                if !ctx.body.is_scared() {
                    return false;
                }
                ctx.body.roll_out();
                true
            },
        )
    }

    /// Vanilla's idle `RunOne`: follow a tempting player or, as a baby, an adult.
    fn follow_behaviors() -> Vec<(Boxed, i32)> {
        vec![
            (
                Box::new(FollowTemptation::with_close_enough_distance(
                    |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                    |armadillo: &ArmadilloEntity| {
                        if AgeableMob::is_baby(armadillo) {
                            BABY_CLOSE_ENOUGH_DIST
                        } else {
                            DEFAULT_CLOSE_ENOUGH_DIST
                        }
                    },
                    false,
                )),
                EQUAL_WEIGHT,
            ),
            (
                Box::new(BabyFollowAdult::create(
                    ADULT_FOLLOW_RANGE,
                    SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                )),
                EQUAL_WEIGHT,
            ),
        ]
    }

    /// Vanilla's idle wander `RunOne`: stroll, walk to what it looks at or stay put.
    fn wander_behaviors() -> Vec<(Boxed, i32)> {
        vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                EQUAL_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                EQUAL_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(IDLE_MIN_DURATION, IDLE_MAX_DURATION)),
                EQUAL_WEIGHT,
            ),
        ]
    }

    fn idle_activity() -> ActivityData<ArmadilloEntity> {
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
                    )) as Boxed,
                ),
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::with_speed(
                        &vanilla_entities::ARMADILLO,
                        SPEED_MULTIPLIER_WHEN_MAKING_LOVE,
                        MAKE_LOVE_CLOSE_ENOUGH_DISTANCE,
                    )),
                ),
                (
                    IDLE_FOLLOW_PRIORITY,
                    Box::new(GateBehavior::run_one(Self::follow_behaviors())),
                ),
                (
                    IDLE_LOOK_AROUND_PRIORITY,
                    Box::new(RandomLookAround::new(
                        RANDOM_LOOK_INTERVAL,
                        RANDOM_LOOK_MAX_YAW,
                        RANDOM_LOOK_MIN_PITCH,
                        RANDOM_LOOK_MAX_PITCH,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::new(
                        vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
                        Vec::new(),
                        OrderPolicy::Shuffled,
                        RunningPolicy::RunOne,
                        Self::wander_behaviors(),
                    )),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// Vanilla `initScaredActivity`: the armadillo balls up while danger is fresh and it
    /// is not panicking.
    fn scared_activity() -> ActivityData<ArmadilloEntity> {
        ActivityData::with_conditions(
            Activity::PANIC,
            SCARED_FIRST_PRIORITY,
            vec![Box::new(ArmadilloBallUp::new())],
            vec![
                (
                    memory::DANGER_DETECTED_RECENTLY.key(),
                    MemoryStatus::ValuePresent,
                ),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
            ],
        )
    }

    /// Vanilla `ArmadilloAi.updateActivity`.
    pub(super) fn update_activity(body: &ArmadilloEntity) {
        body.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::PANIC, Activity::IDLE]);
    }
}
