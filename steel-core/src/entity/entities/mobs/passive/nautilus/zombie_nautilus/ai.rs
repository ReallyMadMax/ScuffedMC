//! Vanilla `ZombieNautilusAi`: the zombie nautilus's brain. Like the nautilus's, but it
//! never panics or breeds, follows food slower and charges slower.

use steel_registry::sound_events;

use super::ZombieNautilusEntity;
use crate::entity::AgeableMob;
use crate::entity::ai::brain::behavior::{
    BehaviorControl, ChargeAttack, CountDownCooldownTicks, FollowTemptation, GateBehavior,
    LookAtTargetSink, MoveToTargetSink, OrderPolicy, RandomStroll, RunningPolicy,
    SetWalkTargetFromLookTarget, StartAttacking,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::entities::NautilusAi;

const SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 0.9;
/// Vanilla `SPEED_WHEN_ATTACKING`, in blocks per tick.
const SPEED_WHEN_ATTACKING: f32 = 0.5;
const ATTACK_KNOCKBACK_FORCE: f32 = 2.0;
/// Vanilla `TIME_BETWEEN_ATTACKS`, in ticks.
const TIME_BETWEEN_ATTACKS: i32 = 80;
/// Vanilla `MAX_CHARGE_DISTANCE` and `MAX_TARGET_DETECTION_DISTANCE`, in blocks.
const MAX_CHARGE_DISTANCE: f64 = 12.0;
const MAX_TARGET_DETECTION_DISTANCE: f64 = 11.0;
/// A tempted zombie nautilus stops this close, as a baby and as an adult.
const BABY_TEMPTED_CLOSE_ENOUGH_DIST: f64 = 2.5;
const ADULT_TEMPTED_CLOSE_ENOUGH_DIST: f64 = 3.5;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_TEMPT_PRIORITY: i32 = 1;
const IDLE_START_ATTACKING_PRIORITY: i32 = 2;
const IDLE_WANDER_PRIORITY: i32 = 3;
const IDLE_SWIM_WEIGHT: i32 = 2;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 3;
const FIGHT_CHARGE_PRIORITY: i32 = 0;

type Boxed = Box<dyn BehaviorControl<ZombieNautilusEntity>>;

/// The zombie nautilus's brain activities (vanilla `ZombieNautilusAi`).
pub(super) struct ZombieNautilusAi;

impl ZombieNautilusAi {
    /// Vanilla `ZombieNautilusAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<ZombieNautilusEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    fn core_activity() -> ActivityData<ZombieNautilusEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(&memory::CHARGE_COOLDOWN_TICKS)),
                Box::new(CountDownCooldownTicks::new(&memory::ATTACK_TARGET_COOLDOWN)),
            ],
        )
    }

    fn idle_activity() -> ActivityData<ZombieNautilusEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::swim(SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER)),
                IDLE_SWIM_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER,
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
                        |zombie_nautilus| {
                            if AgeableMob::is_baby(zombie_nautilus) {
                                BABY_TEMPTED_CLOSE_ENOUGH_DIST
                            } else {
                                ADULT_TEMPTED_CLOSE_ENOUGH_DIST
                            }
                        },
                        false,
                    )) as Boxed,
                ),
                (
                    IDLE_START_ATTACKING_PRIORITY,
                    Box::new(StartAttacking::create(
                        |_| true,
                        |ctx| NautilusAi::find_nearest_valid_attack_target(ctx.world, ctx.body),
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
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

    fn fight_activity() -> ActivityData<ZombieNautilusEntity> {
        ActivityData::from_priority_pairs(
            Activity::FIGHT,
            vec![(
                FIGHT_CHARGE_PRIORITY,
                Box::new(ChargeAttack::new(
                    TIME_BETWEEN_ATTACKS,
                    NautilusAi::attack_target_conditions(),
                    SPEED_WHEN_ATTACKING,
                    ATTACK_KNOCKBACK_FORCE,
                    MAX_CHARGE_DISTANCE,
                    MAX_TARGET_DETECTION_DISTANCE,
                    &sound_events::ENTITY_ZOMBIE_NAUTILUS_DASH,
                )) as Boxed,
            )],
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::TEMPTING_PLAYER.key(), MemoryStatus::ValueAbsent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (
                    memory::CHARGE_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
            ],
            Vec::new(),
        )
    }

    /// Vanilla `ZombieNautilusAi.updateActivity`.
    pub(super) fn update_activity(body: &ZombieNautilusEntity) {
        body.living_base
            .brain()
            .set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
    }
}
