//! Vanilla `NautilusAi`: the nautilus's brain.

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_entities, vanilla_game_rules,
};
use steel_utils::value_providers::UniformIntProvider;

use super::{AbstractNautilus, NautilusEntity};
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BehaviorControl, BehaviorUtils, ChargeAttack,
    CountDownCooldownTicks, FollowTemptation, GateBehavior, LookAtTargetSink, MoveToTargetSink,
    OrderPolicy, RandomStroll, RunningPolicy, SetWalkTargetFromLookTarget, StartAttacking,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::ai::brain::sensing::is_entity_attackable_ignoring_line_of_sight;
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{AgeableMob, LivingEntity};
use crate::world::World;

const SPEED_MULTIPLIER_WHEN_IDLING_IN_WATER: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.3;
const SPEED_MULTIPLIER_WHEN_MAKING_LOVE: f32 = 0.4;
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 1.6;
/// Vanilla `TIME_BETWEEN_NON_PLAYER_ATTACKS`, in ticks.
const TIME_BETWEEN_NON_PLAYER_ATTACKS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 2400,
    max_inclusive: 3600,
};
/// Vanilla `SPEED_WHEN_ATTACKING`, in blocks per tick.
const SPEED_WHEN_ATTACKING: f32 = 0.6;
const ATTACK_KNOCKBACK_FORCE: f32 = 2.0;
/// Vanilla `ANGER_DURATION`, in ticks.
const ANGER_DURATION: i64 = 400;
/// Vanilla `TIME_BETWEEN_ATTACKS`, in ticks.
const TIME_BETWEEN_ATTACKS: i32 = 80;
/// Vanilla `MAX_CHARGE_DISTANCE` and `MAX_TARGET_DETECTION_DISTANCE`, in blocks.
const MAX_CHARGE_DISTANCE: f64 = 12.0;
const MAX_TARGET_DETECTION_DISTANCE: f64 = 11.0;
/// Off cooldown, a wild nautilus picks a pufferfish to attack with this chance.
const NON_PLAYER_ATTACK_CHANCE: f32 = 0.5;
/// A tempted nautilus stops this close, as a baby and as an adult.
const BABY_TEMPTED_CLOSE_ENOUGH_DIST: f64 = 2.5;
const ADULT_TEMPTED_CLOSE_ENOUGH_DIST: f64 = 3.5;
/// Vanilla `AnimalMakeLove(EntityTypes.NAUTILUS, 0.4F, 2)`.
const MAKE_LOVE_CLOSE_ENOUGH_DISTANCE: i32 = 2;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 1;
const IDLE_TEMPT_PRIORITY: i32 = 2;
const IDLE_START_ATTACKING_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
const IDLE_SWIM_WEIGHT: i32 = 2;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 3;
const FIGHT_CHARGE_PRIORITY: i32 = 0;

type Boxed = Box<dyn BehaviorControl<NautilusEntity>>;

/// The nautilus's brain activities and helpers (vanilla `NautilusAi`).
pub struct NautilusAi;

impl NautilusAi {
    /// Vanilla `ATTACK_TARGET_CONDITIONS`: armor stands only while mobs may grief, and
    /// only within the world border.
    pub(super) fn attack_target_conditions() -> TargetingConditions {
        TargetingConditions::for_combat().selector(|target, world| {
            (world.get_game_rule(&vanilla_game_rules::MOB_GRIEFING)
                || target.entity_type() != &vanilla_entities::ARMOR_STAND)
                && world
                    .world_border_snapshot()
                    .is_within_bounds(target.bounding_box())
        })
    }

    /// Vanilla `NautilusAi.initMemories`: a fresh nautilus waits before hunting.
    pub(super) fn init_memories(body: &dyn LivingEntity) {
        body.living_base().brain().set_memory(
            &memory::ATTACK_TARGET_COOLDOWN,
            BehaviorUtils::sample(TIME_BETWEEN_NON_PLAYER_ATTACKS),
        );
    }

    /// Vanilla `NautilusAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<NautilusEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    fn core_activity() -> ActivityData<NautilusEntity> {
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
                Box::new(CountDownCooldownTicks::new(&memory::CHARGE_COOLDOWN_TICKS)),
                Box::new(CountDownCooldownTicks::new(&memory::ATTACK_TARGET_COOLDOWN)),
            ],
        )
    }

    fn idle_activity() -> ActivityData<NautilusEntity> {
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
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::with_speed(
                        &vanilla_entities::NAUTILUS,
                        SPEED_MULTIPLIER_WHEN_MAKING_LOVE,
                        MAKE_LOVE_CLOSE_ENOUGH_DISTANCE,
                    )),
                ),
                (
                    IDLE_TEMPT_PRIORITY,
                    Box::new(FollowTemptation::with_close_enough_distance(
                        |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                        |nautilus| {
                            if AgeableMob::is_baby(nautilus) {
                                BABY_TEMPTED_CLOSE_ENOUGH_DIST
                            } else {
                                ADULT_TEMPTED_CLOSE_ENOUGH_DIST
                            }
                        },
                        false,
                    )),
                ),
                (
                    IDLE_START_ATTACKING_PRIORITY,
                    Box::new(StartAttacking::create(
                        |_| true,
                        |ctx| Self::find_nearest_valid_attack_target(ctx.world, ctx.body),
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

    fn fight_activity() -> ActivityData<NautilusEntity> {
        ActivityData::from_priority_pairs(
            Activity::FIGHT,
            vec![(
                FIGHT_CHARGE_PRIORITY,
                Box::new(ChargeAttack::new(
                    TIME_BETWEEN_ATTACKS,
                    Self::attack_target_conditions(),
                    SPEED_WHEN_ATTACKING,
                    ATTACK_KNOCKBACK_FORCE,
                    MAX_CHARGE_DISTANCE,
                    MAX_TARGET_DETECTION_DISTANCE,
                    &sound_events::ENTITY_NAUTILUS_DASH,
                )),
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

    /// Vanilla `findNearestValidAttackTarget`: a wild adult in water attacks whoever it is
    /// angry at, or now and then a nearby pufferfish.
    pub fn find_nearest_valid_attack_target<N: AbstractNautilus>(
        world: &Arc<World>,
        body: &N,
    ) -> Option<LivingEntityHandle> {
        if BehaviorUtils::is_breeding(body)
            || !body.is_in_water()
            || AgeableMob::is_baby(body)
            || body.is_tame()
        {
            return None;
        }

        let brain = body.living_base().brain();
        let angry_at = brain
            .get_memory(&memory::ANGRY_AT)
            .and_then(|uuid| world.get_entity_by_uuid(&uuid))
            .and_then(LivingEntityHandle::new)
            .filter(|target| {
                target.living().is_some_and(|living| {
                    living.is_in_water()
                        && is_entity_attackable_ignoring_line_of_sight(world, body, living)
                })
            });
        if angry_at.is_some() {
            return angry_at;
        }

        if brain.has_memory_value(&memory::ATTACK_TARGET_COOLDOWN) {
            return None;
        }

        brain.set_memory(
            &memory::ATTACK_TARGET_COOLDOWN,
            BehaviorUtils::sample(TIME_BETWEEN_NON_PLAYER_ATTACKS),
        );
        if rand::random::<f32>() < NON_PLAYER_ATTACK_CHANCE {
            return None;
        }
        brain
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)?
            .find_closest(body, |target| {
                target.living().is_some_and(Self::is_hostile_target)
            })
    }

    /// Vanilla `setAngerTarget`: remembers `target` for a while if it may be attacked.
    pub(super) fn set_anger_target(
        world: &World,
        body: &dyn LivingEntity,
        target: &dyn LivingEntity,
    ) {
        if is_entity_attackable_ignoring_line_of_sight(world, body, target) {
            let brain = body.living_base().brain();
            brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
            brain.set_memory_with_expiry(&memory::ANGRY_AT, target.uuid(), ANGER_DURATION);
        }
    }

    fn is_hostile_target(mob: &dyn LivingEntity) -> bool {
        mob.is_in_water()
            && REGISTRY
                .entity_types
                .is_in_tag(mob.entity_type(), &EntityTypeTag::NAUTILUS_HOSTILES)
    }

    /// Vanilla `NautilusAi.updateActivity`.
    pub(super) fn update_activity(body: &NautilusEntity) {
        body.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
    }

    /// Vanilla `NautilusAi.getTemptations`: nautilus food tempts it.
    #[must_use]
    pub fn is_temptation(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::NAUTILUS_FOOD)
    }
}
