//! Vanilla `HoglinAi`.

use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::BlockPos;
use steel_utils::Downcast as _;
use steel_utils::value_providers::UniformIntProvider;

use super::HoglinEntity;
use super::base::{ATTACK_DURATION, ATTACK_INTERVAL, BABY_ATTACK_INTERVAL};
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, BabyFollowAdult, BecomePassiveIfMemoryPresent, BehaviorBuilder,
    BehaviorContext, BehaviorControl, BehaviorUtils, DoNothing, EraseMemoryIf, GateBehavior,
    LookAtTargetSink, MeleeAttack, MoveToTargetSink, RandomStroll, SetEntityLookTargetSometimes,
    SetWalkTargetAwayFrom, SetWalkTargetFromAttackTargetIfTargetOutOfReach,
    SetWalkTargetFromLookTarget, StartAttacking, StopAttackingIfTargetInvalid,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::ai::brain::sensing::is_entity_attackable;
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{AgeableMob, LivingEntity as _, Mob as _, SharedEntity};
use crate::world::World;

/// Vanilla `REPELLENT_DETECTION_RANGE_HORIZONTAL`, the repellent's reach.
const REPELLENT_RANGE: f64 = 8.0;
/// Vanilla `RETREAT_DURATION`: five to twenty seconds.
const RETREAT_DURATION: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5 * 20,
    max_inclusive: 20 * 20,
};
const DESIRED_DISTANCE_FROM_PIGLIN_WHEN_IDLING: i32 = 8;
const DESIRED_DISTANCE_FROM_PIGLIN_WHEN_RETREATING: i32 = 15;
/// Vanilla `REPELLENT_PACIFY_TIME`.
const REPELLENT_PACIFY_TIME: i64 = 200;
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5,
    max_inclusive: 16,
};
const SPEED_MULTIPLIER_WHEN_AVOIDING_REPELLENT: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_RETREATING: f32 = 1.3;
const SPEED_MULTIPLIER_WHEN_MAKING_LOVE: f32 = 0.6;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.4;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 0.6;
const MAKE_LOVE_CLOSE_ENOUGH: i32 = 2;
const CHASE_SPEED_MODIFIER: f32 = 1.0;
/// Vanilla `maybeRetaliate`: a new attacker this much further than the current target is
/// ignored.
const RETALIATE_MUCH_FURTHER: f64 = 4.0;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_DISTANCE: f32 = 8.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH: i32 = 3;
const STROLL_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const DO_NOTHING_WEIGHT: i32 = 1;
const DO_NOTHING_MIN: i32 = 30;
const DO_NOTHING_MAX: i32 = 60;
const CORE_PRIORITY: i32 = 0;
const ACTIVITY_PRIORITY: i32 = 10;

type Boxed = Box<dyn BehaviorControl<HoglinEntity>>;

/// The hoglin's brain activities (vanilla `HoglinAi`).
pub(super) struct HoglinAi;

impl HoglinAi {
    /// Vanilla `getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<HoglinEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
            Self::retreat_activity(),
        ]
    }

    fn core_activity() -> ActivityData<HoglinEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_PRIORITY,
            vec![
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
            ],
        )
    }

    fn idle_activity() -> ActivityData<HoglinEntity> {
        ActivityData::create(
            Activity::IDLE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(BecomePassiveIfMemoryPresent::create(
                    &memory::NEAREST_REPELLENT,
                    REPELLENT_PACIFY_TIME,
                )),
                Box::new(Self::make_love()),
                Box::new(SetWalkTargetAwayFrom::pos(
                    &memory::NEAREST_REPELLENT,
                    SPEED_MULTIPLIER_WHEN_AVOIDING_REPELLENT,
                    DESIRED_DISTANCE_FROM_PIGLIN_WHEN_IDLING,
                    true,
                )),
                Box::new(StartAttacking::create(
                    |_: &BehaviorContext<'_, HoglinEntity>| true,
                    |ctx: &BehaviorContext<'_, HoglinEntity>| {
                        Self::find_nearest_valid_attack_target(ctx.body)
                    },
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    HoglinEntity::is_adult,
                    SetWalkTargetAwayFrom::entity(
                        &memory::NEAREST_VISIBLE_ADULT_PIGLIN,
                        SPEED_MULTIPLIER_WHEN_IDLING,
                        DESIRED_DISTANCE_FROM_PIGLIN_WHEN_IDLING,
                        false,
                    ),
                )),
                Box::new(Self::look_sometimes()),
                Box::new(BabyFollowAdult::create(
                    ADULT_FOLLOW_RANGE,
                    SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                )),
                Box::new(Self::idle_movement()),
            ],
        )
    }

    fn fight_activity() -> ActivityData<HoglinEntity> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(BecomePassiveIfMemoryPresent::create(
                    &memory::NEAREST_REPELLENT,
                    REPELLENT_PACIFY_TIME,
                )),
                Box::new(Self::make_love()),
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    CHASE_SPEED_MODIFIER,
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    HoglinEntity::is_adult,
                    MeleeAttack::create(|_| true, ATTACK_INTERVAL),
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    |hoglin: &HoglinEntity| AgeableMob::is_baby(hoglin),
                    MeleeAttack::create(|_| true, BABY_ATTACK_INTERVAL),
                )),
                Box::new(StopAttackingIfTargetInvalid::create(|_, _| false)),
                Box::new(EraseMemoryIf::create(
                    Self::is_breeding,
                    &memory::ATTACK_TARGET,
                )),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    fn retreat_activity() -> ActivityData<HoglinEntity> {
        ActivityData::with_erased_memory(
            Activity::AVOID,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(SetWalkTargetAwayFrom::entity(
                    &memory::AVOID_TARGET,
                    SPEED_MULTIPLIER_WHEN_RETREATING,
                    DESIRED_DISTANCE_FROM_PIGLIN_WHEN_RETREATING,
                    false,
                )),
                Box::new(Self::idle_movement()),
                Box::new(Self::look_sometimes()),
                Box::new(EraseMemoryIf::create(
                    Self::wants_to_stop_fleeing,
                    &memory::AVOID_TARGET,
                )),
            ],
            memory::AVOID_TARGET.key(),
        )
    }

    fn make_love() -> impl BehaviorControl<HoglinEntity> {
        AnimalMakeLove::with_speed(
            &vanilla_entities::HOGLIN,
            SPEED_MULTIPLIER_WHEN_MAKING_LOVE,
            MAKE_LOVE_CLOSE_ENOUGH,
        )
    }

    fn look_sometimes() -> impl BehaviorControl<HoglinEntity> {
        SetEntityLookTargetSometimes::create(LOOK_DISTANCE, LOOK_INTERVAL_MIN, LOOK_INTERVAL_MAX)
    }

    /// Vanilla `createIdleMovementBehaviors`.
    fn idle_movement() -> GateBehavior<HoglinEntity> {
        GateBehavior::run_one(vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)) as Boxed,
                STROLL_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH,
                )),
                WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(DO_NOTHING_MIN, DO_NOTHING_MAX)),
                DO_NOTHING_WEIGHT,
            ),
        ])
    }

    /// Vanilla `updateActivity`: switches activity, voicing a change.
    pub(super) fn update_activity(hoglin: &HoglinEntity) {
        let brain = hoglin.living_base().brain();
        let old_activity = brain.active_non_core_activity();
        brain.set_active_activity_to_first_valid(&[
            Activity::FIGHT,
            Activity::AVOID,
            Activity::IDLE,
        ]);
        if brain.active_non_core_activity() != old_activity
            && let Some(sound) = Self::sound_for_current_activity(hoglin)
        {
            hoglin.make_sound(Some(sound));
        }
        hoglin.set_aggressive(brain.has_memory_value(&memory::ATTACK_TARGET));
    }

    /// Vanilla `onHitTarget`: an adult rallies the herd, or retreats from outnumbering
    /// piglins.
    pub(super) fn on_hit_target(hoglin: &HoglinEntity, target: &SharedEntity) {
        if AgeableMob::is_baby(hoglin) {
            return;
        }
        if target.entity_type() == &vanilla_entities::PIGLIN
            && Self::piglins_outnumber_hoglins(hoglin)
        {
            Self::set_avoid_target(hoglin, target);
            Self::broadcast_retreat(hoglin, target);
        } else {
            Self::broadcast_attack_target(hoglin, target);
        }
    }

    fn broadcast_retreat(hoglin: &HoglinEntity, target: &SharedEntity) {
        Self::for_visible_adult_hoglins(hoglin, |other| {
            Self::retreat_from_nearest_target(other, SharedEntity::clone(target));
        });
    }

    fn retreat_from_nearest_target(hoglin: &HoglinEntity, new_avoid_target: SharedEntity) {
        let brain = hoglin.living_base().brain();
        let remembered = |memory| {
            brain
                .get_memory(memory)
                .map(|target: LivingEntityHandle| SharedEntity::clone(target.entity()))
        };
        let nearest = BehaviorUtils::nearest_target(
            hoglin,
            remembered(&memory::AVOID_TARGET),
            new_avoid_target,
        );
        let nearest =
            BehaviorUtils::nearest_target(hoglin, remembered(&memory::ATTACK_TARGET), nearest);
        Self::set_avoid_target(hoglin, &nearest);
    }

    fn set_avoid_target(hoglin: &HoglinEntity, avoid_target: &SharedEntity) {
        let Some(handle) = LivingEntityHandle::new(SharedEntity::clone(avoid_target)) else {
            return;
        };
        let brain = hoglin.living_base().brain();
        brain.erase_memory(&memory::ATTACK_TARGET);
        brain.erase_memory(&memory::WALK_TARGET);
        brain.set_memory_with_expiry(
            &memory::AVOID_TARGET,
            handle,
            i64::from(BehaviorUtils::sample(RETREAT_DURATION)),
        );
    }

    /// Vanilla `findNearestValidAttackTarget`: a visible attackable player, unless
    /// pacified or breeding.
    fn find_nearest_valid_attack_target(hoglin: &HoglinEntity) -> Option<LivingEntityHandle> {
        if Self::is_pacified(hoglin) || Self::is_breeding(hoglin) {
            return None;
        }
        hoglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER)
            .map(LivingEntityHandle::from)
    }

    /// Vanilla `isPosNearNearestRepellent`.
    pub(super) fn is_pos_near_nearest_repellent(hoglin: &HoglinEntity, pos: BlockPos) -> bool {
        hoglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_REPELLENT)
            .is_some_and(|repellent| repellent.closer_than(pos, REPELLENT_RANGE))
    }

    fn wants_to_stop_fleeing(hoglin: &HoglinEntity) -> bool {
        hoglin.is_adult() && !Self::piglins_outnumber_hoglins(hoglin)
    }

    fn piglins_outnumber_hoglins(hoglin: &HoglinEntity) -> bool {
        if AgeableMob::is_baby(hoglin) {
            return false;
        }
        let brain = hoglin.living_base().brain();
        let piglins = brain
            .get_memory(&memory::VISIBLE_ADULT_PIGLIN_COUNT)
            .unwrap_or(0);
        let hoglins = brain
            .get_memory(&memory::VISIBLE_ADULT_HOGLIN_COUNT)
            .unwrap_or(0)
            + 1;
        piglins > hoglins
    }

    /// Vanilla `wasHurtBy`: calms down, then a baby flees and an adult may strike back.
    pub(super) fn was_hurt_by(world: &World, hoglin: &HoglinEntity, attacker: &SharedEntity) {
        let brain = hoglin.living_base().brain();
        brain.erase_memory(&memory::PACIFIED);
        brain.erase_memory(&memory::BREED_TARGET);
        if AgeableMob::is_baby(hoglin) {
            Self::retreat_from_nearest_target(hoglin, SharedEntity::clone(attacker));
        } else {
            Self::maybe_retaliate(world, hoglin, attacker);
        }
    }

    fn maybe_retaliate(world: &World, hoglin: &HoglinEntity, attacker: &SharedEntity) {
        let attacker_type = attacker.entity_type();
        if hoglin.living_base().brain().is_active(Activity::AVOID)
            && attacker_type == &vanilla_entities::PIGLIN
        {
            return;
        }
        if attacker_type == &vanilla_entities::HOGLIN
            || BehaviorUtils::is_other_target_much_further_away_than_current_attack_target(
                hoglin,
                attacker.as_ref(),
                RETALIATE_MUCH_FURTHER,
            )
        {
            return;
        }
        if attacker
            .as_living_entity()
            .is_some_and(|living| is_entity_attackable(world, hoglin, living))
        {
            Self::set_attack_target(hoglin, attacker);
            Self::broadcast_attack_target(hoglin, attacker);
        }
    }

    fn set_attack_target(hoglin: &HoglinEntity, target: &SharedEntity) {
        let Some(handle) = LivingEntityHandle::new(SharedEntity::clone(target)) else {
            return;
        };
        let brain = hoglin.living_base().brain();
        brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        brain.erase_memory(&memory::BREED_TARGET);
        brain.set_memory_with_expiry(&memory::ATTACK_TARGET, handle, ATTACK_DURATION);
    }

    fn broadcast_attack_target(hoglin: &HoglinEntity, target: &SharedEntity) {
        Self::for_visible_adult_hoglins(hoglin, |other| {
            Self::set_attack_target_if_closer_than_current(other, target);
        });
    }

    fn set_attack_target_if_closer_than_current(hoglin: &HoglinEntity, new_target: &SharedEntity) {
        if Self::is_pacified(hoglin) {
            return;
        }
        let current = hoglin
            .living_base()
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()));
        let nearest =
            BehaviorUtils::nearest_target(hoglin, current, SharedEntity::clone(new_target));
        Self::set_attack_target(hoglin, &nearest);
    }

    /// Vanilla `getSoundForCurrentActivity`.
    pub(super) fn sound_for_current_activity(hoglin: &HoglinEntity) -> Option<SoundEventRef> {
        let activity = hoglin.living_base().brain().active_non_core_activity()?;
        Some(if activity == Activity::AVOID || hoglin.is_converting() {
            &sound_events::ENTITY_HOGLIN_RETREAT
        } else if activity == Activity::FIGHT {
            &sound_events::ENTITY_HOGLIN_ANGRY
        } else if hoglin
            .living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_REPELLENT)
        {
            &sound_events::ENTITY_HOGLIN_RETREAT
        } else {
            &sound_events::ENTITY_HOGLIN_AMBIENT
        })
    }

    /// Vanilla `getVisibleAdultHoglins`, visited in order.
    fn for_visible_adult_hoglins(hoglin: &HoglinEntity, mut visit: impl FnMut(&HoglinEntity)) {
        let Some(hoglins) = hoglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ADULT_HOGLINS)
        else {
            return;
        };
        for other in hoglins.iter() {
            if let Some(other) = other.entity().downcast_ref::<HoglinEntity>() {
                visit(other);
            }
        }
    }

    fn is_breeding(hoglin: &HoglinEntity) -> bool {
        hoglin
            .living_base()
            .brain()
            .has_memory_value(&memory::BREED_TARGET)
    }

    /// Vanilla `isPacified`.
    pub(super) fn is_pacified(hoglin: &HoglinEntity) -> bool {
        hoglin
            .living_base()
            .brain()
            .has_memory_value(&memory::PACIFIED)
    }
}
