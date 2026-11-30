//! Vanilla `SnifferAi`.

use steel_registry::entity_data::SnifferState;
use steel_registry::vanilla_entities;

use super::SnifferEntity;
use super::behaviors::{Digging, FeelingHappy, FinishedDigging, Scenting, Searching, Sniffing};
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BehaviorContext, BehaviorControl, CountDownCooldownTicks,
    DoNothing, FollowTemptation, GateBehavior, LookAtTargetSink, MoveToTargetSink, RandomStroll,
    SetEntityLookTarget, SetWalkTargetFromLookTarget, Swim,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{AgeableMob, LivingEntity};

/// Vanilla `SnifferAi.MAX_LOOK_DISTANCE`, in blocks.
const MAX_LOOK_DISTANCE: f32 = 6.0;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
/// Chance per tick of jumping while swimming.
const SWIM_JUMP_CHANCE: f32 = 0.8;
const MOVE_TO_TARGET_MIN_TIMEOUT: i32 = 500;
const MOVE_TO_TARGET_MAX_TIMEOUT: i32 = 700;
/// A tempted sniffer stops this close to the player, in blocks.
const TEMPTED_CLOSE_ENOUGH_DISTANCE: f64 = 3.5;
const BABY_TEMPTED_CLOSE_ENOUGH_DISTANCE: f64 = 2.5;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const FEELING_HAPPY_MIN_DURATION: i32 = 40;
const FEELING_HAPPY_MAX_DURATION: i32 = 100;
const SCENTING_MIN_DURATION: i32 = 40;
const SCENTING_MAX_DURATION: i32 = 80;
const SNIFFING_MIN_DURATION: i32 = 40;
const SNIFFING_MAX_DURATION: i32 = 80;
const DIGGING_MIN_DURATION: i32 = 160;
const DIGGING_MAX_DURATION: i32 = 180;
const FINISHED_DIGGING_DURATION: i32 = 40;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const DO_NOTHING_MIN_DURATION: i32 = 5;
const DO_NOTHING_MAX_DURATION: i32 = 20;
const CORE_FIRST_PRIORITY: i32 = 0;
const SNIFF_SEARCHING_PRIORITY: i32 = 0;
const DIG_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 0;
const IDLE_TEMPT_PRIORITY: i32 = 1;
const IDLE_LOOK_PRIORITY: i32 = 2;
const IDLE_FEELING_HAPPY_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const IDLE_SCENTING_WEIGHT: i32 = 1;
const IDLE_SNIFFING_WEIGHT: i32 = 1;
const IDLE_LOOK_AT_PLAYER_WEIGHT: i32 = 1;
const IDLE_STROLL_WEIGHT: i32 = 1;
const IDLE_STAND_STILL_WEIGHT: i32 = 2;

/// The sniffer's brain activities (vanilla `SnifferAi`).
pub struct SnifferAi;

type Boxed = Box<dyn BehaviorControl<SnifferEntity>>;

impl SnifferAi {
    /// Vanilla `SnifferAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<SnifferEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::sniffing_activity(),
            Self::dig_activity(),
        ]
    }

    /// Drops the spot being sniffed for or dug and goes back to idling.
    pub(super) fn reset_sniffing(sniffer: &SnifferEntity) {
        let brain = sniffer.living_base().brain();
        brain.erase_memory(&memory::SNIFFER_DIGGING);
        brain.erase_memory(&memory::SNIFFER_SNIFFING_TARGET);
        sniffer.transition_to(SnifferState::Idling);
    }

    /// Runs [`Self::reset_sniffing`] ahead of a behavior's start.
    fn reset_sniffing_on_start(ctx: &BehaviorContext<'_, SnifferEntity>) {
        Self::reset_sniffing(ctx.body);
    }

    fn core_activity() -> ActivityData<SnifferEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_JUMP_CHANCE)),
                Box::new(
                    AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)
                        .before_start(Self::reset_sniffing_on_start),
                ),
                Box::new(MoveToTargetSink::with_timeout(
                    MOVE_TO_TARGET_MIN_TIMEOUT,
                    MOVE_TO_TARGET_MAX_TIMEOUT,
                )),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    fn sniffing_activity() -> ActivityData<SnifferEntity> {
        ActivityData::from_priority_pairs(
            Activity::SNIFF,
            vec![(SNIFF_SEARCHING_PRIORITY, Box::new(Searching::new()))],
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (
                    memory::SNIFFER_SNIFFING_TARGET.key(),
                    MemoryStatus::ValuePresent,
                ),
                (memory::WALK_TARGET.key(), MemoryStatus::ValuePresent),
            ],
            Vec::new(),
        )
    }

    fn dig_activity() -> ActivityData<SnifferEntity> {
        ActivityData::from_priority_pairs(
            Activity::DIG,
            vec![
                (
                    DIG_PRIORITY,
                    Box::new(Digging::new(DIGGING_MIN_DURATION, DIGGING_MAX_DURATION)),
                ),
                (
                    DIG_PRIORITY,
                    Box::new(FinishedDigging::new(FINISHED_DIGGING_DURATION)),
                ),
            ],
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::SNIFFER_DIGGING.key(), MemoryStatus::ValuePresent),
            ],
            Vec::new(),
        )
    }

    fn idle_activity() -> ActivityData<SnifferEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                IDLE_WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(Scenting::new(SCENTING_MIN_DURATION, SCENTING_MAX_DURATION)),
                IDLE_SCENTING_WEIGHT,
            ),
            (
                Box::new(Sniffing::new(SNIFFING_MIN_DURATION, SNIFFING_MAX_DURATION)),
                IDLE_SNIFFING_WEIGHT,
            ),
            (
                Box::new(SetEntityLookTarget::create_for_type(
                    &vanilla_entities::PLAYER,
                    MAX_LOOK_DISTANCE,
                )),
                IDLE_LOOK_AT_PLAYER_WEIGHT,
            ),
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                IDLE_STROLL_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(
                    DO_NOTHING_MIN_DURATION,
                    DO_NOTHING_MAX_DURATION,
                )),
                IDLE_STAND_STILL_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(
                        AnimalMakeLove::new(&vanilla_entities::SNIFFER)
                            .before_start(Self::reset_sniffing_on_start),
                    ),
                ),
                (
                    IDLE_TEMPT_PRIORITY,
                    Box::new(
                        FollowTemptation::with_close_enough_distance(
                            |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                            Self::tempted_close_enough_distance,
                            false,
                        )
                        .before_start(Self::reset_sniffing_on_start),
                    ),
                ),
                (
                    IDLE_LOOK_PRIORITY,
                    Box::new(LookAtTargetSink::new(
                        LOOK_AT_TARGET_MIN_DURATION,
                        LOOK_AT_TARGET_MAX_DURATION,
                    )),
                ),
                (
                    IDLE_FEELING_HAPPY_PRIORITY,
                    Box::new(FeelingHappy::new(
                        FEELING_HAPPY_MIN_DURATION,
                        FEELING_HAPPY_MAX_DURATION,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::run_one(wander)),
                ),
            ],
            vec![(memory::SNIFFER_DIGGING.key(), MemoryStatus::ValueAbsent)],
            Vec::new(),
        )
    }

    fn tempted_close_enough_distance(sniffer: &SnifferEntity) -> f64 {
        if AgeableMob::is_baby(sniffer) {
            BABY_TEMPTED_CLOSE_ENOUGH_DISTANCE
        } else {
            TEMPTED_CLOSE_ENOUGH_DISTANCE
        }
    }

    /// Vanilla `SnifferAi.updateActivity`.
    pub(super) fn update_activity(sniffer: &SnifferEntity) {
        sniffer
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::DIG, Activity::SNIFF, Activity::IDLE]);
    }
}
