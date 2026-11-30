//! Vanilla `CreakingAi`.

use super::{ATTACK_INTERVAL, CreakingEntity, SPEED_MULTIPLIER_WHEN_IDLING};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::behavior::{
    BehaviorContext, BehaviorControl, DoNothing, GateBehavior, LookAtTargetSink, MeleeAttack,
    MoveToTargetSink, RandomStroll, SetEntityLookTargetSometimes,
    SetWalkTargetFromAttackTargetIfTargetOutOfReach, SetWalkTargetFromLookTarget, StartAttacking,
    StopAttackingIfTargetInvalid, Swim,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};

const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 8.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const STROLL_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const DO_NOTHING_WEIGHT: i32 = 1;
const DO_NOTHING_MIN_DURATION: i32 = 30;
const DO_NOTHING_MAX_DURATION: i32 = 60;
const CHASE_SPEED_MODIFIER: f32 = 1.0;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_FIRST_PRIORITY: i32 = 10;
const FIGHT_FIRST_PRIORITY: i32 = 10;

/// The creaking's brain activities (vanilla `CreakingAi`).
pub(super) struct CreakingAi;

impl CreakingAi {
    /// Vanilla `CreakingAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<CreakingEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    fn core_activity() -> ActivityData<CreakingEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::with_extra_start_condition(
                    SWIM_CHANCE,
                    CreakingEntity::can_move,
                )),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
            ],
        )
    }

    fn idle_activity() -> ActivityData<CreakingEntity> {
        let wander: Vec<(Box<dyn BehaviorControl<CreakingEntity>>, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                STROLL_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(
                    DO_NOTHING_MIN_DURATION,
                    DO_NOTHING_MAX_DURATION,
                )),
                DO_NOTHING_WEIGHT,
            ),
        ];
        ActivityData::create(
            Activity::IDLE,
            IDLE_FIRST_PRIORITY,
            vec![
                Box::new(StartAttacking::create(
                    |ctx: &BehaviorContext<'_, CreakingEntity>| ctx.body.is_active(),
                    |ctx: &BehaviorContext<'_, CreakingEntity>| {
                        ctx.brain()
                            .get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER)
                            .map(LivingEntityHandle::from)
                    },
                )),
                Box::new(SetEntityLookTargetSometimes::create(
                    LOOK_TARGET_MAX_DISTANCE,
                    LOOK_INTERVAL_MIN,
                    LOOK_INTERVAL_MAX,
                )),
                Box::new(GateBehavior::run_one(wander)),
            ],
        )
    }

    fn fight_activity() -> ActivityData<CreakingEntity> {
        ActivityData::with_conditions(
            Activity::FIGHT,
            FIGHT_FIRST_PRIORITY,
            vec![
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    CHASE_SPEED_MODIFIER,
                )),
                Box::new(MeleeAttack::create(
                    CreakingEntity::can_move,
                    ATTACK_INTERVAL,
                )),
                Box::new(StopAttackingIfTargetInvalid::create(
                    |ctx: &BehaviorContext<'_, CreakingEntity>, target: &LivingEntityHandle| {
                        !Self::is_attack_target_still_reachable(ctx.body, target)
                    },
                )),
            ],
            vec![(memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent)],
        )
    }

    /// Whether `target` is among the players the creaking can see and attack.
    fn is_attack_target_still_reachable(
        creaking: &CreakingEntity,
        target: &LivingEntityHandle,
    ) -> bool {
        creaking
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYERS)
            .is_some_and(|players| players.contains(&**target.entity()))
    }

    /// Vanilla `CreakingAi.updateActivity`: a frozen creaking idles; otherwise it
    /// fights while it has an attack target.
    pub(super) fn update_activity(creaking: &CreakingEntity) {
        let brain = creaking.living_base().brain();
        if creaking.can_move() {
            brain.set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
        } else {
            brain.use_default_activity();
        }
    }
}
