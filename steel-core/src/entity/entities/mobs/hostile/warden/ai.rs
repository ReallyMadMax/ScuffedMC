//! Vanilla `WardenAi`.

use steel_utils::BlockPos;

use super::WardenEntity;
use super::behaviors::{
    Digging, Emerging, Roar, SetRoarTarget, SetWardenLookTarget, Sniffing, SonicBoom, TryToSniff,
};
use crate::entity::LivingEntity as _;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, BlockPosTracker, DoNothing, ForceUnmount,
    GateBehavior, GoToTargetLocation, LookAtTargetSink, MeleeAttack, MoveToTargetSink, OrderPolicy,
    RandomStroll, RunningPolicy, SetEntityLookTarget,
    SetWalkTargetFromAttackTargetIfTargetOutOfReach, StopAttackingIfTargetInvalid, Swim,
    registered,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::world::World;

/// Vanilla `DIGGING_DURATION`: `ceil(100)` ticks.
const DIGGING_DURATION: i32 = 100;
/// Vanilla `EMERGE_DURATION`: `ceil(133.6)` ticks.
pub(super) const EMERGE_DURATION: i32 = 134;
/// Vanilla `ROAR_DURATION`: `ceil(84)` ticks.
pub(super) const ROAR_DURATION: i32 = 84;
/// Vanilla `SNIFFING_DURATION`: `ceil(83.2)` ticks.
const SNIFFING_DURATION: i32 = 84;
/// Vanilla `DIGGING_COOLDOWN`: ticks without a disturbance before it digs away.
const DIGGING_COOLDOWN: i64 = 1200;
/// Vanilla `DISTURBANCE_LOCATION_EXPIRY_TIME`.
const DISTURBANCE_LOCATION_EXPIRY_TIME: i64 = 100;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.5;
const SPEED_MULTIPLIER_WHEN_INVESTIGATING: f32 = 0.7;
const SPEED_MULTIPLIER_WHEN_FIGHTING: f32 = 1.2;
const MELEE_ATTACK_COOLDOWN: i32 = 18;
/// Vanilla `Swim(0.8F)`.
const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const IDLE_STROLL_WEIGHT: i32 = 2;
const IDLE_DO_NOTHING_WEIGHT: i32 = 1;
const IDLE_DO_NOTHING_MIN_DURATION: i32 = 30;
const IDLE_DO_NOTHING_MAX_DURATION: i32 = 60;
/// Vanilla `GoToTargetLocation.create(DISTURBANCE_LOCATION, 2, 0.7F)`.
const INVESTIGATE_CLOSE_ENOUGH_DISTANCE: i32 = 2;
/// Vanilla `createAttributes`: the follow range the fight looks across.
const FOLLOW_RANGE: f32 = 24.0;
const CORE_PRIORITY: i32 = 0;
const EMERGE_PRIORITY: i32 = 5;
const DIG_UNMOUNT_PRIORITY: i32 = 0;
const DIG_PRIORITY: i32 = 1;
const IDLE_PRIORITY: i32 = 10;
const INVESTIGATE_PRIORITY: i32 = 5;
const SNIFF_PRIORITY: i32 = 5;
const ROAR_PRIORITY: i32 = 10;
const FIGHT_PRIORITY: i32 = 10;

type Boxed = Box<dyn BehaviorControl<WardenEntity>>;

/// The warden's brain activities (vanilla `WardenAi`).
pub(super) struct WardenAi;

impl WardenAi {
    /// Vanilla `getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<WardenEntity>> {
        vec![
            Self::core_activity(),
            Self::emerge_activity(),
            Self::digging_activity(),
            Self::idle_activity(),
            Self::roar_activity(),
            Self::fight_activity(),
            Self::investigate_activity(),
            Self::sniffing_activity(),
        ]
    }

    /// Vanilla `updateActivity`.
    pub(super) fn update_activity(warden: &WardenEntity) {
        warden
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[
                Activity::EMERGE,
                Activity::DIG,
                Activity::ROAR,
                Activity::FIGHT,
                Activity::INVESTIGATE,
                Activity::SNIFF,
                Activity::IDLE,
            ]);
    }

    fn core_activity() -> ActivityData<WardenEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_CHANCE)),
                Box::new(SetWardenLookTarget::create()),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
            ],
        )
    }

    fn emerge_activity() -> ActivityData<WardenEntity> {
        ActivityData::with_erased_memory(
            Activity::EMERGE,
            EMERGE_PRIORITY,
            vec![Box::new(Emerging::create(EMERGE_DURATION))],
            memory::IS_EMERGING.key(),
        )
    }

    fn digging_activity() -> ActivityData<WardenEntity> {
        ActivityData::from_priority_pairs(
            Activity::DIG,
            vec![
                (
                    DIG_UNMOUNT_PRIORITY,
                    Box::new(ForceUnmount::create()) as Boxed,
                ),
                (DIG_PRIORITY, Box::new(Digging::create(DIGGING_DURATION))),
            ],
            vec![
                (memory::ROAR_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::DIG_COOLDOWN.key(), MemoryStatus::ValueAbsent),
            ],
            Vec::new(),
        )
    }

    fn idle_activity() -> ActivityData<WardenEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                IDLE_STROLL_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(
                    IDLE_DO_NOTHING_MIN_DURATION,
                    IDLE_DO_NOTHING_MAX_DURATION,
                )),
                IDLE_DO_NOTHING_WEIGHT,
            ),
        ];
        ActivityData::create(
            Activity::IDLE,
            IDLE_PRIORITY,
            vec![
                Box::new(SetRoarTarget::create()),
                Box::new(TryToSniff::create()),
                Box::new(GateBehavior::new(
                    vec![(memory::IS_SNIFFING.key(), MemoryStatus::ValueAbsent)],
                    Vec::new(),
                    OrderPolicy::Shuffled,
                    RunningPolicy::RunOne,
                    wander,
                )),
            ],
        )
    }

    fn investigate_activity() -> ActivityData<WardenEntity> {
        ActivityData::with_erased_memory(
            Activity::INVESTIGATE,
            INVESTIGATE_PRIORITY,
            vec![
                Box::new(SetRoarTarget::create()),
                Box::new(GoToTargetLocation::create(
                    &memory::DISTURBANCE_LOCATION,
                    INVESTIGATE_CLOSE_ENOUGH_DISTANCE,
                    SPEED_MULTIPLIER_WHEN_INVESTIGATING,
                )),
            ],
            memory::DISTURBANCE_LOCATION.key(),
        )
    }

    fn sniffing_activity() -> ActivityData<WardenEntity> {
        ActivityData::with_erased_memory(
            Activity::SNIFF,
            SNIFF_PRIORITY,
            vec![
                Box::new(SetRoarTarget::create()),
                Box::new(Sniffing::create(SNIFFING_DURATION)),
            ],
            memory::IS_SNIFFING.key(),
        )
    }

    fn roar_activity() -> ActivityData<WardenEntity> {
        ActivityData::with_erased_memory(
            Activity::ROAR,
            ROAR_PRIORITY,
            vec![Box::new(Roar::create())],
            memory::ROAR_TARGET.key(),
        )
    }

    fn fight_activity() -> ActivityData<WardenEntity> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            FIGHT_PRIORITY,
            vec![
                Box::new(Self::dig_cooldown_setter()),
                Box::new(StopAttackingIfTargetInvalid::create_with_callback(
                    |ctx: &BehaviorContext<'_, WardenEntity>, target: &LivingEntityHandle| {
                        !ctx.body.anger_level().is_angry()
                            || !ctx.body.can_target_entity(target.entity().as_ref())
                    },
                    Self::on_target_invalid,
                    false,
                )),
                Box::new(SetEntityLookTarget::create_matching_for_body(
                    |body: &WardenEntity, entity: &LivingEntityHandle| {
                        Self::is_target(body, entity)
                    },
                    FOLLOW_RANGE,
                )),
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    SPEED_MULTIPLIER_WHEN_FIGHTING,
                )),
                Box::new(SonicBoom::create()),
                Box::new(MeleeAttack::create(|_| true, MELEE_ATTACK_COOLDOWN)),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    /// Vanilla `DIG_COOLDOWN_SETTER`: fighting keeps the dig cooldown fresh.
    fn dig_cooldown_setter() -> impl BehaviorControl<WardenEntity> {
        BehaviorBuilder::create(
            (registered(&memory::DIG_COOLDOWN),),
            |ctx: &BehaviorContext<'_, WardenEntity>, (cooldown,)| {
                if cooldown.try_get().is_some() {
                    cooldown.set_with_expiry(ctx.brain(), (), DIGGING_COOLDOWN);
                }
                true
            },
        )
    }

    fn is_target(warden: &WardenEntity, entity: &LivingEntityHandle) -> bool {
        warden
            .living_base()
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .is_some_and(|target| target.entity().id() == entity.entity().id())
    }

    /// Vanilla `onTargetInvalid`.
    fn on_target_invalid(ctx: &BehaviorContext<'_, WardenEntity>, target: &LivingEntityHandle) {
        if !ctx.body.can_target_entity(target.entity().as_ref()) {
            ctx.body.clear_anger(target.entity().as_ref());
        }
        Self::set_dig_cooldown(ctx.body);
    }

    /// Vanilla `setDigCooldown`: refreshes a running dig cooldown.
    pub(super) fn set_dig_cooldown(warden: &WardenEntity) {
        let brain = warden.living_base().brain();
        if brain.has_memory_value(&memory::DIG_COOLDOWN) {
            brain.set_memory_with_expiry(&memory::DIG_COOLDOWN, (), DIGGING_COOLDOWN);
        }
    }

    /// Vanilla `setDisturbanceLocation`: makes the warden investigate `pos`.
    pub(super) fn set_disturbance_location(warden: &WardenEntity, world: &World, pos: BlockPos) {
        let brain = warden.living_base().brain();
        if !world.is_block_within_world_border(pos)
            || warden.entity_angry_at().is_some()
            || brain.has_memory_value(&memory::ATTACK_TARGET)
        {
            return;
        }
        Self::set_dig_cooldown(warden);
        brain.set_memory_with_expiry(
            &memory::SNIFF_COOLDOWN,
            (),
            DISTURBANCE_LOCATION_EXPIRY_TIME,
        );
        brain.set_memory_with_expiry(
            &memory::LOOK_TARGET,
            BlockPosTracker::new(pos).into(),
            DISTURBANCE_LOCATION_EXPIRY_TIME,
        );
        brain.set_memory_with_expiry(
            &memory::DISTURBANCE_LOCATION,
            pos,
            DISTURBANCE_LOCATION_EXPIRY_TIME,
        );
        brain.erase_memory(&memory::WALK_TARGET);
    }
}
