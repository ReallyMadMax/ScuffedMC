//! Vanilla `HappyGhastAi`: the ghastling's brain.

use steel_utils::value_providers::UniformIntProvider;

use super::HappyGhastEntity;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::behavior::{
    AnimalPanic, BabyFollowAdult, BehaviorControl, CountDownCooldownTicks, FollowTemptation,
    GateBehavior, LookAtTargetSink, MoveToTargetSink, RandomStroll, SetWalkTargetFromLookTarget,
    Swim,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};

const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 1.1;
/// Vanilla `HappyGhast.SPEED_MULTIPLIER_WHEN_PANICKING`.
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
/// Vanilla `BABY_GHAST_CLOSE_ENOUGH_DIST`: a tempted ghastling stops this close.
const BABY_GHAST_CLOSE_ENOUGH_DIST: f64 = 3.0;
/// Vanilla `ADULT_FOLLOW_RANGE`.
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 3,
    max_inclusive: 16,
};
/// Chance per tick of jumping while swimming.
const SWIM_JUMP_CHANCE: f32 = 0.8;
/// Panicking ghastlings flee to spots this many blocks above the usual range.
const PANIC_FLY_HEIGHT: i32 = 0;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_TEMPT_PRIORITY: i32 = 1;
const IDLE_FOLLOW_PLAYER_PRIORITY: i32 = 2;
const IDLE_FOLLOW_ADULT_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
const IDLE_FLY_WEIGHT: i32 = 1;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 1;

/// The ghastling's brain activities (vanilla `HappyGhastAi`).
pub struct HappyGhastAi;

type Boxed = Box<dyn BehaviorControl<HappyGhastEntity>>;

impl HappyGhastAi {
    /// Vanilla `HappyGhastAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<HappyGhastEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::panic_activity(),
        ]
    }

    fn core_activity() -> ActivityData<HappyGhastEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_JUMP_CHANCE)),
                Box::new(AnimalPanic::flying(
                    SPEED_MULTIPLIER_WHEN_PANICKING,
                    PANIC_FLY_HEIGHT,
                )),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    fn idle_activity() -> ActivityData<HappyGhastEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::fly(SPEED_MULTIPLIER_WHEN_IDLING)),
                IDLE_FLY_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                IDLE_WALK_TO_LOOK_TARGET_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    IDLE_TEMPT_PRIORITY,
                    Box::new(FollowTemptation::with_close_enough_distance(
                        |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                        |_| BABY_GHAST_CLOSE_ENOUGH_DIST,
                        true,
                    )),
                ),
                (
                    IDLE_FOLLOW_PLAYER_PRIORITY,
                    Box::new(BabyFollowAdult::create_following(
                        ADULT_FOLLOW_RANGE,
                        |_| SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                        &memory::NEAREST_VISIBLE_PLAYER,
                        true,
                    )),
                ),
                (
                    IDLE_FOLLOW_ADULT_PRIORITY,
                    Box::new(BabyFollowAdult::create_following(
                        ADULT_FOLLOW_RANGE,
                        |_| SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                        &memory::NEAREST_VISIBLE_ADULT,
                        true,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::run_one(wander)),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    fn panic_activity() -> ActivityData<HappyGhastEntity> {
        ActivityData::from_priority_pairs(
            Activity::PANIC,
            Vec::new(),
            vec![(memory::IS_PANICKING.key(), MemoryStatus::ValuePresent)],
            Vec::new(),
        )
    }

    /// Vanilla `HappyGhastAi.updateActivity`.
    pub(super) fn update_activity(ghast: &HappyGhastEntity) {
        ghast
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::PANIC, Activity::IDLE]);
    }
}
