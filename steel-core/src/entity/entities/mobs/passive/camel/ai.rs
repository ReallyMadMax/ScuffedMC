//! Vanilla `CamelAi`.

use steel_registry::vanilla_entities;
use steel_utils::value_providers::UniformIntProvider;

use super::Camel;
use crate::entity::AgeableMob;
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, Behavior, BehaviorBuilder, BehaviorContext,
    BehaviorControl, BehaviorHooks, CountDownCooldownTicks, DoNothing, FollowTemptation,
    GateBehavior, LookAtTargetSink, MoveToTargetSink, OrderPolicy, RandomLookAround, RandomStroll,
    RunningPolicy, SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, Swim,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};

/// Vanilla `SPEED_MULTIPLIER_WHEN_PANICKING`.
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 4.0;
/// Vanilla `SPEED_MULTIPLIER_WHEN_IDLING`.
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 2.0;
/// Vanilla `SPEED_MULTIPLIER_WHEN_TEMPTED`.
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 2.5;
/// Vanilla `SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT`.
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 2.5;
/// Vanilla `FollowTemptation`: a tempted calf stops this close, in blocks...
const BABY_TEMPTED_CLOSE_ENOUGH: f64 = 2.5;
/// ...and an adult this close.
const ADULT_TEMPTED_CLOSE_ENOUGH: f64 = 3.5;
/// Vanilla `ADULT_FOLLOW_RANGE`, in blocks.
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5,
    max_inclusive: 16,
};
/// Vanilla `Swim(0.8F)`.
const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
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
/// Vanilla `RandomSitting(20)`: a camel keeps a pose at least this many seconds.
const MINIMAL_POSE_SECONDS: i64 = 20;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_LOOK_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 1;
const IDLE_FOLLOW_PRIORITY: i32 = 2;
const IDLE_LOOK_AROUND_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
/// Every idle `RunOne` choice weighs the same.
const EQUAL_WEIGHT: i32 = 1;

type Boxed<C> = Box<dyn BehaviorControl<C>>;

/// The camel's brain activities (vanilla `CamelAi`), shared by camel husks.
pub(super) struct CamelAi;

impl CamelAi {
    /// Vanilla `CamelAi.getActivities`.
    pub(super) fn activities<C: Camel>() -> Vec<ActivityData<C>> {
        vec![Self::core_activity::<C>(), Self::idle_activity::<C>()]
    }

    fn core_activity<C: Camel>() -> ActivityData<C> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_CHANCE)),
                // Vanilla `CamelPanic`: a camel a mob steers never panics, and it springs
                // to its feet as it starts to.
                Box::new(
                    AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)
                        .only_start_if(|camel: &C| !camel.is_mob_controlled())
                        .before_start(|ctx: &BehaviorContext<'_, C>| {
                            ctx.body.stand_up_instantly();
                        }),
                ),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(&memory::GAZE_COOLDOWN_TICKS)),
            ],
        )
    }

    fn can_move<C: Camel>(camel: &C) -> bool {
        !camel.refuse_to_move()
    }

    /// Vanilla's idle follow `RunOne`: a tempting player or, as a calf, an adult.
    fn follow_behaviors<C: Camel>() -> Vec<(Boxed<C>, i32)> {
        vec![
            (
                Box::new(FollowTemptation::with_close_enough_distance(
                    |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                    |camel: &C| {
                        if AgeableMob::is_baby(camel) {
                            BABY_TEMPTED_CLOSE_ENOUGH
                        } else {
                            ADULT_TEMPTED_CLOSE_ENOUGH
                        }
                    },
                    false,
                )),
                EQUAL_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::can_move::<C>,
                    BabyFollowAdult::create(
                        ADULT_FOLLOW_RANGE,
                        SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                    ),
                )),
                EQUAL_WEIGHT,
            ),
        ]
    }

    /// Vanilla's idle wander `RunOne`: stroll, walk to what it looks at, sit or stand,
    /// or stay put.
    fn wander_behaviors<C: Camel>() -> Vec<(Boxed<C>, i32)> {
        vec![
            (
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::can_move::<C>,
                    RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING),
                )),
                EQUAL_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::can_move::<C>,
                    SetWalkTargetFromLookTarget::create(
                        SPEED_MULTIPLIER_WHEN_IDLING,
                        WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                    ),
                )),
                EQUAL_WEIGHT,
            ),
            (Box::new(RandomSitting::new()), EQUAL_WEIGHT),
            (
                Box::new(DoNothing::new(IDLE_MIN_DURATION, IDLE_MAX_DURATION)),
                EQUAL_WEIGHT,
            ),
        ]
    }

    fn idle_activity<C: Camel>() -> ActivityData<C> {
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
                    )) as Boxed<C>,
                ),
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::new(&vanilla_entities::CAMEL)),
                ),
                (
                    IDLE_FOLLOW_PRIORITY,
                    Box::new(GateBehavior::run_one(Self::follow_behaviors::<C>())),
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
                        Self::wander_behaviors::<C>(),
                    )),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// Vanilla `CamelAi.updateActivity`.
    pub(super) fn update_activity<C: Camel>(body: &C) {
        body.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::IDLE]);
    }
}

/// Vanilla `CamelAi.RandomSitting`: a settled camel on firm ground sits down or stands
/// up.
pub(super) struct RandomSitting;

impl RandomSitting {
    const fn new() -> Behavior<Self> {
        Behavior::new(Vec::new(), Self)
    }
}

impl<C: Camel> BehaviorHooks<C> for RandomSitting {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, C>) -> bool {
        let camel = ctx.body;
        !camel.is_in_water()
            && camel.pose_time() >= MINIMAL_POSE_SECONDS * i64::from(steel_utils::TICKS_PER_SECOND)
            && !camel.is_leashed()
            && camel.on_ground()
            && !camel.has_controlling_passenger()
            && camel.can_camel_change_pose()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, C>) {
        let camel = ctx.body;
        if camel.is_camel_sitting() {
            camel.stand_up();
        } else if !camel.is_panicking() {
            camel.sit_down();
        }
    }
}
