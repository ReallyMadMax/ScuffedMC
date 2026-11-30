//! Vanilla `BreezeAi`.

use std::sync::atomic::{AtomicI32, Ordering};

use steel_registry::sound_events;

use super::BreezeEntity;
use super::behaviors::{LongJump, Shoot, ShootWhenStuck, Slide};
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorControl, BehaviorHooks, DoNothing, GateBehavior,
    LookAtTargetSink, MoveToTargetSink, RandomStroll, StartAttacking, StopAttackingIfTargetInvalid,
    Swim,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::ai::brain::sensing::is_entity_attackable;
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{Entity as _, EntityPose, LivingEntity as _};

/// Vanilla `SPEED_MULTIPLIER_WHEN_SLIDING`.
pub(super) const SPEED_MULTIPLIER_WHEN_SLIDING: f32 = 0.6;
/// Vanilla `TICKS_TO_REMEMBER_SEEN_TARGET`.
const TICKS_TO_REMEMBER_SEEN_TARGET: i32 = 100;
/// Vanilla `SlideToTargetSink(20, 40)`.
const SLIDE_MIN_TIMEOUT: i32 = 20;
const SLIDE_MAX_TIMEOUT: i32 = 40;
/// Vanilla `SlideToTargetSink.stop`: a slide that ends in a fight is followed by a shot.
pub(super) const SHOOT_AFTER_SLIDE_TICKS: i64 = 60;
const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const IDLE_DO_NOTHING_MIN_DURATION: i32 = 20;
const IDLE_DO_NOTHING_MAX_DURATION: i32 = 100;
const IDLE_DO_NOTHING_WEIGHT: i32 = 1;
const IDLE_STROLL_WEIGHT: i32 = 2;
const CORE_PRIORITY: i32 = 0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

type Boxed = Box<dyn BehaviorControl<BreezeEntity>>;

/// The breeze's brain activities (vanilla `BreezeAi`).
pub(super) struct BreezeAi;

impl BreezeAi {
    /// Vanilla `getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<BreezeEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    /// Vanilla `updateActivity`.
    pub(super) fn update_activity(breeze: &BreezeEntity) {
        breeze
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
    }

    fn core_activity() -> ActivityData<BreezeEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_CHANCE)),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
            ],
        )
    }

    fn idle_activity() -> ActivityData<BreezeEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(DoNothing::new(
                    IDLE_DO_NOTHING_MIN_DURATION,
                    IDLE_DO_NOTHING_MAX_DURATION,
                )),
                IDLE_DO_NOTHING_WEIGHT,
            ),
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_SLIDING)),
                IDLE_STROLL_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    0,
                    Box::new(StartAttacking::create(
                        |_: &BehaviorContext<'_, BreezeEntity>| true,
                        |ctx: &BehaviorContext<'_, BreezeEntity>| {
                            ctx.brain().get_memory(&memory::NEAREST_ATTACKABLE)
                        },
                    )) as Boxed,
                ),
                (
                    1,
                    Box::new(StartAttacking::create(
                        |_: &BehaviorContext<'_, BreezeEntity>| true,
                        |ctx: &BehaviorContext<'_, BreezeEntity>| {
                            ctx.body.hurt_by().and_then(LivingEntityHandle::new)
                        },
                    )),
                ),
                (2, Box::new(SlideToTargetSink::create())),
                (3, Box::new(GateBehavior::run_one(wander))),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    fn fight_activity() -> ActivityData<BreezeEntity> {
        let positives_left = AtomicI32::new(0);
        ActivityData::from_priority_pairs(
            Activity::FIGHT,
            vec![
                (
                    0,
                    Box::new(StopAttackingIfTargetInvalid::create(
                        move |ctx: &BehaviorContext<'_, BreezeEntity>,
                              target: &LivingEntityHandle| {
                            !Self::was_attackable_recently(ctx, target, &positives_left)
                        },
                    )) as Boxed,
                ),
                (1, Box::new(Shoot::create())),
                (2, Box::new(LongJump::create())),
                (3, Box::new(ShootWhenStuck::create())),
                (4, Box::new(Slide::create())),
            ],
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            Vec::new(),
        )
    }

    /// Vanilla `Sensor.wasEntityAttackableLastNTicks(body, 100)`: attackable now, or within
    /// the last hundred checks.
    fn was_attackable_recently(
        ctx: &BehaviorContext<'_, BreezeEntity>,
        target: &LivingEntityHandle,
        positives_left: &AtomicI32,
    ) -> bool {
        let attackable = target
            .living()
            .is_some_and(|living| is_entity_attackable(ctx.world, ctx.body, living));
        if attackable {
            positives_left.store(TICKS_TO_REMEMBER_SEEN_TARGET, Ordering::Relaxed);
            return true;
        }
        positives_left.fetch_sub(1, Ordering::Relaxed) > 0
    }
}

/// Vanilla `BreezeAi.SlideToTargetSink`: walks to its walk target as a slide.
struct SlideToTargetSink<B> {
    sink: B,
}

impl SlideToTargetSink<()> {
    fn create() -> Behavior<SlideToTargetSink<MoveToTargetSink>> {
        MoveToTargetSink::with_timeout(SLIDE_MIN_TIMEOUT, SLIDE_MAX_TIMEOUT)
            .wrap_hooks(|sink| SlideToTargetSink { sink })
    }
}

impl<B: BehaviorHooks<BreezeEntity>> BehaviorHooks<BreezeEntity> for SlideToTargetSink<B> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        self.sink.check_extra_start_conditions(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        self.sink.start(ctx);
        ctx.body.play_sound(
            &sound_events::ENTITY_BREEZE_SLIDE,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        ctx.body.set_pose(EntityPose::Sliding);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        self.sink.tick(ctx);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        self.sink.stop(ctx);
        ctx.body.set_pose(EntityPose::Standing);
        let brain = ctx.brain();
        if brain.has_memory_value(&memory::ATTACK_TARGET) {
            brain.set_memory_with_expiry(&memory::BREEZE_SHOOT, (), SHOOT_AFTER_SLIDE_TICKS);
        }
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        self.sink.can_still_use(ctx)
    }

    fn timed_out(&self, end_timestamp: i64, timestamp: i64) -> bool {
        self.sink.timed_out(end_timestamp, timestamp)
    }
}
