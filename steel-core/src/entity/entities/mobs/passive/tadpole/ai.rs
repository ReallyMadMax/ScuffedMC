//! Vanilla `TadpoleAi`.

use steel_registry::vanilla_entities;

use super::TadpoleEntity;
use crate::entity::ai::brain::behavior::{
    AnimalPanic, BehaviorBuilder, BehaviorControl, CountDownCooldownTicks, FollowTemptation,
    GateBehavior, LookAtTargetSink, MoveToTargetSink, OrderPolicy, RandomStroll, RunningPolicy,
    SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{Entity, LivingEntity};

const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER: f32 = 0.5;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const SWIM_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 3;
const STAY_IN_WATER_WEIGHT: i32 = 5;
const CORE_FIRST_PRIORITY: i32 = 0;
const LOOK_PRIORITY: i32 = 0;
const TEMPT_PRIORITY: i32 = 1;
const WANDER_PRIORITY: i32 = 2;

/// The tadpole's brain activities (vanilla `TadpoleAi`).
pub(super) struct TadpoleAi;

impl TadpoleAi {
    /// Vanilla `TadpoleAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<TadpoleEntity>> {
        vec![Self::core_activity(), Self::idle_activity()]
    }

    fn core_activity() -> ActivityData<TadpoleEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)),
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

    fn idle_activity() -> ActivityData<TadpoleEntity> {
        let wander: Vec<(Box<dyn BehaviorControl<TadpoleEntity>>, i32)> = vec![
            (
                Box::new(RandomStroll::swim(SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER)),
                SWIM_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if(|tadpole: &TadpoleEntity| {
                    tadpole.is_in_water()
                })),
                STAY_IN_WATER_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    LOOK_PRIORITY,
                    Box::new(SetEntityLookTargetSometimes::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_TARGET_MAX_DISTANCE,
                        LOOK_INTERVAL_MIN,
                        LOOK_INTERVAL_MAX,
                    )),
                ),
                (
                    TEMPT_PRIORITY,
                    Box::new(FollowTemptation::new(|_| SPEED_MULTIPLIER_WHEN_TEMPTED)),
                ),
                (
                    WANDER_PRIORITY,
                    Box::new(GateBehavior::new(
                        vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
                        Vec::new(),
                        OrderPolicy::Ordered,
                        RunningPolicy::TryAll,
                        wander,
                    )),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// Vanilla `TadpoleAi.updateActivity`.
    pub(super) fn update_activity(tadpole: &TadpoleEntity) {
        tadpole
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::IDLE]);
    }
}
