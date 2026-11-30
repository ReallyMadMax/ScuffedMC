//! Vanilla `PiglinAi`.

use std::sync::atomic::{AtomicI32, Ordering};

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_game_rules::{MOB_GRIEFING, UNIVERSAL_ANGER};
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{sound_events, vanilla_entities, vanilla_items};
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::value_providers::UniformIntProvider;
use steel_utils::{Downcast as _, DowncastType as _};

use super::PiglinEntity;
use super::behaviors::{
    RememberIfHoglinWasKilled, StartAdmiringItemIfSeen, StartHuntingHoglin,
    StopAdmiringIfItemTooFarAway, StopAdmiringIfTiredOfTryingToReachItem,
    StopHoldingItemIfNoLongerAdmiring,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::behavior::{
    BackUpIfTooClose, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils,
    CopyMemoryWithExpiry, CrossbowAttack, DismountOrSkipMounting, DoNothing, EraseMemoryIf,
    GateBehavior, GoToTargetLocation, GoToWantedItem, InteractWith, InteractWithDoor,
    LookAtTargetSink, MeleeAttack, Mount, MoveToTargetSink, RandomStroll, SetEntityLookTarget,
    SetLookAndInteract, SetWalkTargetAwayFrom, SetWalkTargetFromAttackTargetIfTargetOutOfReach,
    SetWalkTargetFromLookTarget, SpearApproach, SpearAttack, SpearRetreat, StartAttacking,
    StartCelebratingIfTargetDead, StopAttackingIfTargetInvalid, StopBeingAngryIfTargetDead,
    TriggerGate,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, LivingEntityList};
use crate::entity::ai::brain::sensing::{
    is_entity_attackable, is_entity_attackable_ignoring_line_of_sight,
};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::ai::goal::random_pos::land_random_pos;
use crate::entity::entities::{HoglinEntity, ItemEntity};
use crate::entity::{AbstractPiglin, Entity, LivingEntity, Mob as _, RemovalReason, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::World;

/// Vanilla `PLAYER_ANGER_RANGE`.
const PLAYER_ANGER_RANGE: f64 = 16.0;
/// Vanilla `ANGER_DURATION`.
const ANGER_DURATION: i64 = 600;
/// Vanilla `ADMIRE_DURATION`.
const ADMIRE_DURATION: i64 = 119;
/// Vanilla `MAX_DISTANCE_TO_WALK_TO_ITEM`.
const MAX_DISTANCE_TO_WALK_TO_ITEM: i32 = 9;
/// Vanilla `MAX_TIME_TO_WALK_TO_ITEM`.
const MAX_TIME_TO_WALK_TO_ITEM: i32 = 200;
/// Vanilla `HOW_LONG_TIME_TO_DISABLE_ADMIRE_WALKING_IF_CANT_REACH_ITEM`.
const DISABLE_ADMIRE_WALKING_TIME: i64 = 200;
/// Vanilla `CELEBRATION_TIME`.
const CELEBRATION_TIME: i64 = 300;
/// Vanilla `TIME_BETWEEN_HUNTS`: thirty seconds to two minutes.
pub(crate) const TIME_BETWEEN_HUNTS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 30 * 20,
    max_inclusive: 120 * 20,
};
/// Vanilla `BABY_FLEE_DURATION_AFTER_GETTING_HIT`.
const BABY_FLEE_DURATION_AFTER_GETTING_HIT: i64 = 100;
/// Vanilla `HIT_BY_PLAYER_MEMORY_TIMEOUT`.
const HIT_BY_PLAYER_MEMORY_TIMEOUT: i64 = 400;
/// Vanilla `MAX_WALK_DISTANCE_TO_START_RIDING`.
const MAX_WALK_DISTANCE_TO_START_RIDING: i32 = 8;
const RIDE_START_INTERVAL: UniformIntProvider = UniformIntProvider {
    min_inclusive: 10 * 20,
    max_inclusive: 40 * 20,
};
const RIDE_DURATION: UniformIntProvider = UniformIntProvider {
    min_inclusive: 10 * 20,
    max_inclusive: 30 * 20,
};
const RETREAT_DURATION: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5 * 20,
    max_inclusive: 20 * 20,
};
const MELEE_ATTACK_COOLDOWN: i32 = 20;
const EAT_COOLDOWN: i64 = 200;
const DESIRED_DISTANCE_FROM_ENTITY_WHEN_AVOIDING: i32 = 12;
const MAX_LOOK_DIST: f32 = 8.0;
const MAX_LOOK_DIST_FOR_PLAYER_HOLDING_LOVED_ITEM: f32 = 14.0;
const INTERACTION_RANGE: i32 = 8;
const MIN_DESIRED_DIST_FROM_TARGET_WHEN_HOLDING_CROSSBOW: i32 = 5;
const SPEED_WHEN_STRAFING_BACK_FROM_TARGET: f32 = 0.75;
const DESIRED_DISTANCE_FROM_ZOMBIFIED: f64 = 6.0;
const AVOID_ZOMBIFIED_DURATION: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5 * 20,
    max_inclusive: 7 * 20,
};
const BABY_AVOID_NEMESIS_DURATION: UniformIntProvider = AVOID_ZOMBIFIED_DURATION;
/// Vanilla `PROBABILITY_OF_CELEBRATION_DANCE`.
const PROBABILITY_OF_CELEBRATION_DANCE: f32 = 0.1;
const SPEED_MULTIPLIER_WHEN_AVOIDING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_RETREATING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_MOUNTING: f32 = 0.8;
const SPEED_MULTIPLIER_WHEN_GOING_TO_WANTED_ITEM: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_GOING_TO_CELEBRATE_LOCATION: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_DANCING: f32 = 0.6;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.6;
const REPELLENT_AVOID_DISTANCE: i32 = 8;
const CELEBRATE_CLOSE_ENOUGH: i32 = 2;
const DANCE_CLOSE_ENOUGH: i32 = 4;
const CELEBRATE_STROLL_HORIZONTAL: i32 = 2;
const CELEBRATE_STROLL_VERTICAL: i32 = 1;
const CELEBRATE_DO_NOTHING_MIN: i32 = 10;
const CELEBRATE_DO_NOTHING_MAX: i32 = 20;
const IDLE_DO_NOTHING_MIN: i32 = 30;
const IDLE_DO_NOTHING_MAX: i32 = 60;
const INTERACT_STOP_DISTANCE: i32 = 2;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH: i32 = 3;
const LOOK_AT_PLAYER_INTERACT_RANGE: i32 = 4;
/// Vanilla `maybeRetaliate`: a new attacker this much further than the current target is
/// ignored.
const RETALIATE_MUCH_FURTHER: f64 = 4.0;
/// Vanilla `getRandomNearbyPos`: `LandRandomPos.getPos(body, 4, 2)`.
const NEARBY_POS_HORIZONTAL: i32 = 4;
const NEARBY_POS_VERTICAL: i32 = 2;
const THROW_HEIGHT: f64 = 1.0;
const SPEAR_SPEED: f64 = 1.0;
const SPEAR_APPROACH_DISTANCE: f32 = 10.0;
const SPEAR_TARGET_IN_RANGE_RADIUS: f32 = 2.0;
const CHASE_SPEED: f32 = 1.0;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const CORE_PRIORITY: i32 = 0;
const ACTIVITY_PRIORITY: i32 = 10;
const STROLL_WEIGHT: i32 = 2;
const DEFAULT_WEIGHT: i32 = 1;

type Boxed = Box<dyn BehaviorControl<PiglinEntity>>;

/// The piglin's brain activities and their shared rules (vanilla `PiglinAi`).
pub struct PiglinAi;

impl PiglinAi {
    /// Vanilla `getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<PiglinEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::admire_item_activity(),
            Self::fight_activity(),
            Self::celebrate_activity(),
            Self::retreat_activity(),
            Self::ride_hoglin_activity(),
        ]
    }

    /// Vanilla `initMemories`: a new piglin waits before its first hunt.
    pub(super) fn init_memories(piglin: &PiglinEntity) {
        piglin.living_base().brain().set_memory_with_expiry(
            &memory::HUNTED_RECENTLY,
            true,
            i64::from(BehaviorUtils::sample(TIME_BETWEEN_HUNTS)),
        );
    }

    fn core_activity() -> ActivityData<PiglinEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_PRIORITY,
            vec![
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(InteractWithDoor::create()),
                Box::new(CopyMemoryWithExpiry::create(
                    |piglin: &PiglinEntity| piglin.is_baby(),
                    &memory::NEAREST_VISIBLE_NEMESIS,
                    &memory::AVOID_TARGET,
                    BABY_AVOID_NEMESIS_DURATION,
                )),
                Box::new(CopyMemoryWithExpiry::create(
                    Self::is_near_zombified,
                    &memory::NEAREST_VISIBLE_ZOMBIFIED,
                    &memory::AVOID_TARGET,
                    AVOID_ZOMBIFIED_DURATION,
                )),
                Box::new(StopHoldingItemIfNoLongerAdmiring::create()),
                Box::new(StartAdmiringItemIfSeen::create(ADMIRE_DURATION)),
                Box::new(StartCelebratingIfTargetDead::create(
                    CELEBRATION_TIME,
                    Self::wants_to_dance,
                )),
                Box::new(StopBeingAngryIfTargetDead::create()),
            ],
        )
    }

    fn idle_activity() -> ActivityData<PiglinEntity> {
        ActivityData::create(
            Activity::IDLE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(Self::look_at_player_holding_loved_item(
                    MAX_LOOK_DIST_FOR_PLAYER_HOLDING_LOVED_ITEM,
                )),
                Box::new(Self::start_attacking()),
                Box::new(BehaviorBuilder::trigger_if_then(
                    PiglinEntity::can_hunt_now,
                    StartHuntingHoglin::create(),
                )),
                Box::new(Self::avoid_repellent()),
                Box::new(Self::baby_sometimes_ride_baby_hoglin()),
                Box::new(Self::idle_look_behaviors()),
                Box::new(Self::idle_movement_behaviors()),
                Box::new(SetLookAndInteract::create(
                    &vanilla_entities::PLAYER,
                    LOOK_AT_PLAYER_INTERACT_RANGE,
                )),
            ],
        )
    }

    fn fight_activity() -> ActivityData<PiglinEntity> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(StopAttackingIfTargetInvalid::create(
                    |ctx: &BehaviorContext<'_, PiglinEntity>, target: &LivingEntityHandle| {
                        !Self::is_nearest_valid_attack_target(ctx.world, ctx.body, target)
                    },
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::has_crossbow,
                    BackUpIfTooClose::create(
                        MIN_DESIRED_DIST_FROM_TARGET_WHEN_HOLDING_CROSSBOW,
                        SPEED_WHEN_STRAFING_BACK_FROM_TARGET,
                    ),
                )),
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    CHASE_SPEED,
                )),
                Box::new(SpearApproach::create(SPEAR_SPEED, SPEAR_APPROACH_DISTANCE)),
                Box::new(SpearAttack::create(
                    SPEAR_SPEED,
                    SPEAR_SPEED,
                    SPEAR_TARGET_IN_RANGE_RADIUS,
                )),
                Box::new(SpearRetreat::create(SPEAR_SPEED)),
                Box::new(MeleeAttack::create(|_| true, MELEE_ATTACK_COOLDOWN)),
                Box::new(CrossbowAttack::create()),
                Box::new(RememberIfHoglinWasKilled::create()),
                Box::new(EraseMemoryIf::create(
                    Self::is_near_zombified,
                    &memory::ATTACK_TARGET,
                )),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    fn celebrate_activity() -> ActivityData<PiglinEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(SetEntityLookTarget::create_for_type(
                    &vanilla_entities::PIGLIN,
                    MAX_LOOK_DIST,
                )),
                DEFAULT_WEIGHT,
            ),
            (
                Box::new(RandomStroll::stroll_within(
                    SPEED_MULTIPLIER_WHEN_DANCING,
                    CELEBRATE_STROLL_HORIZONTAL,
                    CELEBRATE_STROLL_VERTICAL,
                )),
                DEFAULT_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(
                    CELEBRATE_DO_NOTHING_MIN,
                    CELEBRATE_DO_NOTHING_MAX,
                )),
                DEFAULT_WEIGHT,
            ),
        ];
        ActivityData::with_erased_memory(
            Activity::CELEBRATE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(Self::avoid_repellent()),
                Box::new(Self::look_at_player_holding_loved_item(
                    MAX_LOOK_DIST_FOR_PLAYER_HOLDING_LOVED_ITEM,
                )),
                Box::new(Self::start_attacking()),
                Box::new(BehaviorBuilder::trigger_if_then(
                    |piglin: &PiglinEntity| !piglin.is_dancing(),
                    GoToTargetLocation::create(
                        &memory::CELEBRATE_LOCATION,
                        CELEBRATE_CLOSE_ENOUGH,
                        SPEED_MULTIPLIER_WHEN_GOING_TO_CELEBRATE_LOCATION,
                    ),
                )),
                Box::new(BehaviorBuilder::trigger_if_then(
                    PiglinEntity::is_dancing,
                    GoToTargetLocation::create(
                        &memory::CELEBRATE_LOCATION,
                        DANCE_CLOSE_ENOUGH,
                        SPEED_MULTIPLIER_WHEN_DANCING,
                    ),
                )),
                Box::new(GateBehavior::run_one(wander)),
            ],
            memory::CELEBRATE_LOCATION.key(),
        )
    }

    fn admire_item_activity() -> ActivityData<PiglinEntity> {
        ActivityData::with_erased_memory(
            Activity::ADMIRE_ITEM,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(GoToWantedItem::create_if(
                    Self::is_not_holding_loved_item_in_off_hand,
                    SPEED_MULTIPLIER_WHEN_GOING_TO_WANTED_ITEM,
                    true,
                    MAX_DISTANCE_TO_WALK_TO_ITEM,
                )),
                Box::new(StopAdmiringIfItemTooFarAway::create(
                    MAX_DISTANCE_TO_WALK_TO_ITEM,
                )),
                Box::new(StopAdmiringIfTiredOfTryingToReachItem::create(
                    MAX_TIME_TO_WALK_TO_ITEM,
                    DISABLE_ADMIRE_WALKING_TIME,
                )),
            ],
            memory::ADMIRING_ITEM.key(),
        )
    }

    fn retreat_activity() -> ActivityData<PiglinEntity> {
        ActivityData::with_erased_memory(
            Activity::AVOID,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(SetWalkTargetAwayFrom::entity(
                    &memory::AVOID_TARGET,
                    SPEED_MULTIPLIER_WHEN_RETREATING,
                    DESIRED_DISTANCE_FROM_ENTITY_WHEN_AVOIDING,
                    true,
                )),
                Box::new(Self::idle_look_behaviors()),
                Box::new(Self::idle_movement_behaviors()),
                Box::new(EraseMemoryIf::create(
                    Self::wants_to_stop_fleeing,
                    &memory::AVOID_TARGET,
                )),
            ],
            memory::AVOID_TARGET.key(),
        )
    }

    fn ride_hoglin_activity() -> ActivityData<PiglinEntity> {
        let mut look_gate = TriggerGate::trigger_one_shuffled(
            Self::look_behaviors()
                .into_iter()
                .chain([(
                    Box::new(BehaviorBuilder::trigger_if(|_: &PiglinEntity| true)) as Boxed,
                    DEFAULT_WEIGHT,
                )])
                .collect(),
        );
        ActivityData::with_erased_memory(
            Activity::RIDE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(Mount::create(SPEED_MULTIPLIER_WHEN_MOUNTING)),
                Box::new(Self::look_at_player_holding_loved_item(MAX_LOOK_DIST)),
                Box::new(BehaviorBuilder::create(
                    (),
                    move |ctx: &BehaviorContext<'_, PiglinEntity>, ()| {
                        ctx.body.is_passenger() && look_gate.try_start(ctx)
                    },
                )),
                Box::new(DismountOrSkipMounting::create(
                    MAX_WALK_DISTANCE_TO_START_RIDING,
                    Self::wants_to_stop_riding,
                )),
            ],
            memory::RIDE_TARGET.key(),
        )
    }

    fn start_attacking() -> impl BehaviorControl<PiglinEntity> {
        StartAttacking::create(
            |ctx: &BehaviorContext<'_, PiglinEntity>| ctx.body.is_adult(),
            |ctx: &BehaviorContext<'_, PiglinEntity>| {
                Self::find_nearest_valid_attack_target(ctx.world, ctx.body)
            },
        )
    }

    fn look_at_player_holding_loved_item(max_dist: f32) -> impl BehaviorControl<PiglinEntity> {
        SetEntityLookTarget::create_matching(
            |entity: &LivingEntityHandle| {
                entity
                    .living()
                    .is_some_and(Self::is_player_holding_loved_item)
            },
            max_dist,
        )
    }

    fn look_behaviors() -> Vec<(Boxed, i32)> {
        vec![
            (
                Box::new(SetEntityLookTarget::create_for_type(
                    &vanilla_entities::PLAYER,
                    MAX_LOOK_DIST,
                )),
                DEFAULT_WEIGHT,
            ),
            (
                Box::new(SetEntityLookTarget::create_for_type(
                    &vanilla_entities::PIGLIN,
                    MAX_LOOK_DIST,
                )),
                DEFAULT_WEIGHT,
            ),
            (
                Box::new(SetEntityLookTarget::create_matching(
                    |_| true,
                    MAX_LOOK_DIST,
                )),
                DEFAULT_WEIGHT,
            ),
        ]
    }

    /// Vanilla `createIdleLookBehaviors`.
    fn idle_look_behaviors() -> GateBehavior<PiglinEntity> {
        let mut behaviors = Self::look_behaviors();
        behaviors.push((
            Box::new(DoNothing::new(IDLE_DO_NOTHING_MIN, IDLE_DO_NOTHING_MAX)),
            DEFAULT_WEIGHT,
        ));
        GateBehavior::run_one(behaviors)
    }

    /// Vanilla `createIdleMovementBehaviors`.
    fn idle_movement_behaviors() -> GateBehavior<PiglinEntity> {
        GateBehavior::run_one(vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)) as Boxed,
                STROLL_WEIGHT,
            ),
            (
                Box::new(InteractWith::of(
                    &vanilla_entities::PIGLIN,
                    INTERACTION_RANGE,
                    &memory::INTERACTION_TARGET,
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    INTERACT_STOP_DISTANCE,
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(BehaviorBuilder::trigger_if_then(
                    Self::doesnt_see_any_player_holding_loved_item,
                    SetWalkTargetFromLookTarget::create(
                        SPEED_MULTIPLIER_WHEN_IDLING,
                        WALK_TO_LOOK_TARGET_CLOSE_ENOUGH,
                    ),
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(IDLE_DO_NOTHING_MIN, IDLE_DO_NOTHING_MAX)),
                DEFAULT_WEIGHT,
            ),
        ])
    }

    fn avoid_repellent() -> impl BehaviorControl<PiglinEntity> {
        SetWalkTargetAwayFrom::pos(
            &memory::NEAREST_REPELLENT,
            SPEED_MULTIPLIER_WHEN_AVOIDING,
            REPELLENT_AVOID_DISTANCE,
            false,
        )
    }

    /// Vanilla `babySometimesRideBabyHoglin`: a baby now and then picks a baby hoglin
    /// to ride.
    fn baby_sometimes_ride_baby_hoglin() -> impl BehaviorControl<PiglinEntity> {
        let ticks_until_next_start = AtomicI32::new(0);
        CopyMemoryWithExpiry::create(
            move |piglin: &PiglinEntity| {
                piglin.is_baby() && tick_down_and_check(&ticks_until_next_start)
            },
            &memory::NEAREST_VISIBLE_BABY_HOGLIN,
            &memory::RIDE_TARGET,
            RIDE_DURATION,
        )
    }

    /// Vanilla `updateActivity`.
    pub(super) fn update_activity(piglin: &PiglinEntity) {
        let brain = piglin.living_base().brain();
        let old_activity = brain.active_non_core_activity();
        brain.set_active_activity_to_first_valid(&[
            Activity::ADMIRE_ITEM,
            Activity::FIGHT,
            Activity::AVOID,
            Activity::CELEBRATE,
            Activity::RIDE,
            Activity::IDLE,
        ]);
        if brain.active_non_core_activity() != old_activity
            && let Some(sound) = Self::sound_for_current_activity(piglin)
        {
            piglin.make_sound(Some(sound));
        }
        piglin.set_aggressive(brain.has_memory_value(&memory::ATTACK_TARGET));
        if !brain.has_memory_value(&memory::RIDE_TARGET) && Self::is_baby_riding_baby(piglin) {
            piglin.stop_riding();
        }
        if !brain.has_memory_value(&memory::CELEBRATE_LOCATION) {
            brain.erase_memory(&memory::DANCING);
        }
        piglin.set_dancing(brain.has_memory_value(&memory::DANCING));
    }

    fn is_baby_riding_baby(piglin: &PiglinEntity) -> bool {
        if !piglin.is_baby() {
            return false;
        }
        piglin.vehicle().is_some_and(|vehicle| {
            (vehicle.downcast_ref::<PiglinEntity>().is_some()
                || vehicle.downcast_ref::<HoglinEntity>().is_some())
                && vehicle
                    .as_living_entity()
                    .is_some_and(LivingEntity::is_baby)
        })
    }

    /// Vanilla `pickUpItem`.
    pub(super) fn pick_up_item(world: &World, piglin: &PiglinEntity, item_entity: &ItemEntity) {
        Self::stop_walking(piglin);
        let stack = item_entity.get_item();
        let taken = if stack.is(&vanilla_items::GOLD_NUGGET) {
            piglin.take_item(world, item_entity, stack.count());
            item_entity.set_removed(RemovalReason::Discarded);
            stack
        } else {
            piglin.take_item(world, item_entity, 1);
            Self::remove_one_item_from_item_entity(item_entity)
        };
        if Self::is_loved_item(&taken) {
            piglin
                .living_base()
                .brain()
                .erase_memory(&memory::TIME_TRYING_TO_REACH_ADMIRE_ITEM);
            Self::hold_in_offhand(piglin, taken);
            Self::admire_gold_item(piglin);
        } else if Self::is_food(&taken) && !Self::has_eaten_recently(piglin) {
            Self::eat(piglin);
        } else {
            let equipped = piglin.equip_item_if_possible(taken.copy_with_count(taken.count()));
            if equipped.is_empty() {
                Self::put_in_inventory(piglin, taken);
            }
        }
    }

    fn hold_in_offhand(piglin: &PiglinEntity, item_stack: ItemStack) {
        if Self::is_holding_item_in_off_hand(piglin) {
            let _ = piglin.spawn_at_location(piglin.equipment_in_slot(EquipmentSlot::OffHand), 0.0);
        }
        piglin.hold_in_off_hand(item_stack);
    }

    fn remove_one_item_from_item_entity(item_entity: &ItemEntity) -> ItemStack {
        let mut source = item_entity.get_item();
        let removed = source.split(1);
        if source.is_empty() {
            item_entity.set_removed(RemovalReason::Discarded);
        } else {
            item_entity.set_item(source);
        }
        removed
    }

    /// Vanilla `stopHoldingOffHandItem`: a finished admire barters gold or keeps the item.
    pub(super) fn stop_holding_off_hand_item(
        world: &World,
        piglin: &PiglinEntity,
        bartering_enabled: bool,
    ) {
        let item_stack = piglin.equipment_in_slot(EquipmentSlot::OffHand);
        piglin
            .living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::OffHand, ItemStack::empty());
        if piglin.is_adult() {
            let barter_currency = Self::is_barter_currency(&item_stack);
            if bartering_enabled && barter_currency {
                Self::throw_items(piglin, piglin.barter_response_items(world));
            } else if !barter_currency {
                let equipped =
                    piglin.equip_item_if_possible(item_stack.copy_with_count(item_stack.count()));
                if equipped.is_empty() {
                    Self::put_in_inventory(piglin, item_stack);
                }
            }
        } else {
            let equipped =
                piglin.equip_item_if_possible(item_stack.copy_with_count(item_stack.count()));
            if equipped.is_empty() {
                let main_hand = piglin.equipment_in_slot(EquipmentSlot::MainHand);
                if Self::is_loved_item(&main_hand) {
                    Self::put_in_inventory(piglin, main_hand);
                } else {
                    Self::throw_items(piglin, vec![main_hand]);
                }
                piglin.hold_in_main_hand(item_stack);
            }
        }
    }

    /// Vanilla `cancelAdmiring`: drops what it was admiring.
    pub(super) fn cancel_admiring(piglin: &PiglinEntity) {
        let off_hand = piglin.equipment_in_slot(EquipmentSlot::OffHand);
        if Self::is_admiring_item(piglin) && !off_hand.is_empty() {
            let _ = piglin.spawn_at_location(off_hand, 0.0);
            piglin
                .living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::OffHand, ItemStack::empty());
        }
    }

    fn put_in_inventory(piglin: &PiglinEntity, item_stack: ItemStack) {
        let leftover = piglin.add_to_inventory(&item_stack);
        Self::throw_items_toward_pos(piglin, vec![leftover], Self::random_nearby_pos(piglin));
    }

    fn throw_items(piglin: &PiglinEntity, items: Vec<ItemStack>) {
        let target = piglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_PLAYER)
            .map_or_else(
                || Self::random_nearby_pos(piglin),
                |player| player.entity().position(),
            );
        Self::throw_items_toward_pos(piglin, items, target);
    }

    fn throw_items_toward_pos(piglin: &PiglinEntity, items: Vec<ItemStack>, target: DVec3) {
        if items.is_empty() {
            return;
        }
        piglin.swing_off_hand();
        for item in items {
            BehaviorUtils::throw_item(piglin, item, target + DVec3::new(0.0, THROW_HEIGHT, 0.0));
        }
    }

    /// Vanilla `wantsToDance`: one hoglin kill in ten, seeded by the game time.
    fn wants_to_dance(piglin: &PiglinEntity, killed: &dyn LivingEntity) -> bool {
        if killed.entity_type() != &vanilla_entities::HOGLIN {
            return false;
        }
        let game_time = piglin.level().map_or(0, |world| world.game_time());
        let mut random = LegacyRandom::from_seed(game_time as u64);
        random.next_f32() < PROBABILITY_OF_CELEBRATION_DANCE
    }

    /// Vanilla `wantsToPickup`.
    pub(super) fn wants_to_pickup(piglin: &PiglinEntity, item_stack: &ItemStack) -> bool {
        let item = item_stack.item();
        if piglin.is_baby() && item.has_tag(&ItemTag::IGNORED_BY_PIGLIN_BABIES) {
            return false;
        }
        if item.has_tag(&ItemTag::PIGLIN_REPELLENTS) {
            return false;
        }
        if Self::is_admiring_disabled(piglin)
            && piglin
                .living_base()
                .brain()
                .has_memory_value(&memory::ATTACK_TARGET)
        {
            return false;
        }
        if Self::is_barter_currency(item_stack) {
            return Self::is_not_holding_loved_item_in_off_hand(piglin);
        }
        let has_space = piglin.can_add_to_inventory(item_stack);
        if item_stack.is(&vanilla_items::GOLD_NUGGET) {
            return has_space;
        }
        if Self::is_food(item_stack) {
            return !Self::has_eaten_recently(piglin) && has_space;
        }
        if Self::is_loved_item(item_stack) {
            Self::is_not_holding_loved_item_in_off_hand(piglin) && has_space
        } else {
            piglin.can_replace_current_item_in_slot(item_stack)
        }
    }

    /// Vanilla `isLovedItem`.
    pub(crate) fn is_loved_item(item_stack: &ItemStack) -> bool {
        item_stack.item().has_tag(&ItemTag::PIGLIN_LOVED)
    }

    /// Vanilla `wantsToStopRiding`.
    fn wants_to_stop_riding(piglin: &PiglinEntity, vehicle: &SharedEntity) -> bool {
        let Some(mob) = vehicle.as_mob() else {
            return false;
        };
        !mob.is_baby()
            || !Entity::is_alive(mob)
            || Self::was_hurt_recently(piglin)
            || Self::was_hurt_recently(mob)
            || (vehicle.downcast_ref::<PiglinEntity>().is_some() && mob.vehicle().is_none())
    }

    fn is_nearest_valid_attack_target(
        world: &World,
        piglin: &PiglinEntity,
        target: &LivingEntityHandle,
    ) -> bool {
        Self::find_nearest_valid_attack_target(world, piglin)
            .is_some_and(|nearest| nearest.entity().id() == target.entity().id())
    }

    fn is_near_zombified(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ZOMBIFIED)
            .is_some_and(|zombified| {
                zombified
                    .entity()
                    .position()
                    .distance_squared(piglin.position())
                    < DESIRED_DISTANCE_FROM_ZOMBIFIED * DESIRED_DISTANCE_FROM_ZOMBIFIED
            })
    }

    /// Vanilla `findNearestValidAttackTarget`.
    fn find_nearest_valid_attack_target(
        world: &World,
        piglin: &PiglinEntity,
    ) -> Option<LivingEntityHandle> {
        if Self::is_near_zombified(piglin) {
            return None;
        }
        let brain = piglin.living_base().brain();
        if let Some(angry_at) = Self::anger_target(world, piglin)
            && angry_at.living().is_some_and(|living| {
                is_entity_attackable_ignoring_line_of_sight(world, piglin, living)
            })
        {
            return Some(angry_at);
        }
        if brain.has_memory_value(&memory::UNIVERSAL_ANGER)
            && let Some(player) = brain.get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER)
        {
            return Some(LivingEntityHandle::from(player));
        }
        if let Some(nemesis) = brain.get_memory(&memory::NEAREST_VISIBLE_NEMESIS) {
            return Some(nemesis);
        }
        brain
            .get_memory(&memory::NEAREST_TARGETABLE_PLAYER_NOT_WEARING_GOLD)
            .map(LivingEntityHandle::from)
            .filter(|player| {
                player
                    .living()
                    .is_some_and(|living| is_entity_attackable(world, piglin, living))
            })
    }

    /// Vanilla `angerNearbyPiglins`: idle piglins near a player who touches their gold.
    pub(crate) fn anger_nearby_piglins(world: &World, player: &Player, only_if_they_see: bool) {
        let area = player.bounding_box().inflate(PLAYER_ANGER_RANGE);
        let universal_anger = world.get_game_rule(&UNIVERSAL_ANGER);
        let shared_player: SharedEntity = match world.get_entity_by_id(player.id()) {
            Some(entity) => entity,
            None => return,
        };
        for entity in world.get_entities_of_class_matching(&area, |entity| {
            entity.downcast_type_key() == PiglinEntity::TYPE_KEY
        }) {
            let Some(piglin) = entity.downcast_ref::<PiglinEntity>() else {
                continue;
            };
            if !Self::is_idle(piglin)
                || (only_if_they_see && !BehaviorUtils::entity_is_visible(piglin, player))
            {
                continue;
            }
            if universal_anger {
                Self::set_anger_target_to_nearest_targetable_player_if_found(
                    world,
                    piglin,
                    &shared_player,
                );
            } else {
                Self::set_anger_target(world, piglin, &shared_player);
            }
        }
    }

    /// Vanilla `mobInteract`: an adult takes offered gold to barter.
    pub(super) fn mob_interact(
        piglin: &PiglinEntity,
        player: &Player,
        hand: InteractionHand,
    ) -> InteractionResult {
        let held = player.inventory.lock().get_item_in_hand(hand).clone();
        if !Self::can_admire(piglin, &held) {
            return InteractionResult::Pass;
        }
        // Vanilla `ItemStack.consumeAndReturn(1, player)`.
        let taken = held.copy_with_count(1);
        if !player.has_infinite_materials() {
            player.inventory.lock().shrink_item_in_hand(hand, 1);
        }
        Self::hold_in_offhand(piglin, taken);
        Self::admire_gold_item(piglin);
        Self::stop_walking(piglin);
        InteractionResult::Success
    }

    /// Vanilla `canAdmire`.
    pub(super) fn can_admire(piglin: &PiglinEntity, item_stack: &ItemStack) -> bool {
        !Self::is_admiring_disabled(piglin)
            && !Self::is_admiring_item(piglin)
            && piglin.is_adult()
            && Self::is_barter_currency(item_stack)
    }

    /// Vanilla `wasHurtBy`.
    pub(super) fn was_hurt_by(world: &World, piglin: &PiglinEntity, attacker: &SharedEntity) {
        if attacker.downcast_ref::<PiglinEntity>().is_some() {
            return;
        }
        if Self::is_holding_item_in_off_hand(piglin) {
            Self::stop_holding_off_hand_item(world, piglin, false);
        }
        let brain = piglin.living_base().brain();
        brain.erase_memory(&memory::CELEBRATE_LOCATION);
        brain.erase_memory(&memory::DANCING);
        brain.erase_memory(&memory::ADMIRING_ITEM);
        if attacker.entity_type() == &vanilla_entities::PLAYER {
            brain.set_memory_with_expiry(
                &memory::ADMIRING_DISABLED,
                true,
                HIT_BY_PLAYER_MEMORY_TIMEOUT,
            );
        }
        if let Some(avoid) = brain.get_memory(&memory::AVOID_TARGET)
            && avoid.entity().entity_type() != attacker.entity_type()
        {
            brain.erase_memory(&memory::AVOID_TARGET);
        }
        let Some(living_attacker) = attacker.as_living_entity() else {
            return;
        };
        if piglin.is_baby() {
            if let Some(handle) = LivingEntityHandle::new(SharedEntity::clone(attacker)) {
                brain.set_memory_with_expiry(
                    &memory::AVOID_TARGET,
                    handle,
                    BABY_FLEE_DURATION_AFTER_GETTING_HIT,
                );
            }
            if is_entity_attackable_ignoring_line_of_sight(world, piglin, living_attacker) {
                Self::broadcast_anger_target(world, piglin, attacker);
            }
        } else if attacker.entity_type() == &vanilla_entities::HOGLIN
            && Self::hoglins_outnumber_piglins(piglin)
        {
            Self::set_avoid_target_and_dont_hunt_for_a_while(piglin, attacker);
            Self::broadcast_retreat(piglin, attacker);
        } else {
            Self::maybe_retaliate(world, piglin, attacker);
        }
    }

    /// Vanilla `maybeRetaliate`.
    pub(crate) fn maybe_retaliate(
        world: &World,
        piglin: &dyn AbstractPiglin,
        attacker: &SharedEntity,
    ) {
        if piglin.living_base().brain().is_active(Activity::AVOID) {
            return;
        }
        let Some(living) = attacker.as_living_entity() else {
            return;
        };
        if !is_entity_attackable_ignoring_line_of_sight(world, piglin, living)
            || BehaviorUtils::is_other_target_much_further_away_than_current_attack_target(
                piglin,
                attacker.as_ref(),
                RETALIATE_MUCH_FURTHER,
            )
        {
            return;
        }
        if attacker.entity_type() == &vanilla_entities::PLAYER
            && world.get_game_rule(&UNIVERSAL_ANGER)
        {
            Self::set_anger_target_to_nearest_targetable_player_if_found(world, piglin, attacker);
            Self::broadcast_universal_anger(world, piglin);
        } else {
            Self::set_anger_target(world, piglin, attacker);
            Self::broadcast_anger_target(world, piglin, attacker);
        }
    }

    /// Vanilla `getSoundForCurrentActivity`.
    pub(super) fn sound_for_current_activity(piglin: &PiglinEntity) -> Option<SoundEventRef> {
        let activity = piglin.living_base().brain().active_non_core_activity()?;
        Some(if activity == Activity::FIGHT {
            &sound_events::ENTITY_PIGLIN_ANGRY
        } else if piglin.is_converting()
            || (activity == Activity::AVOID && Self::is_near_avoid_target(piglin))
        {
            &sound_events::ENTITY_PIGLIN_RETREAT
        } else if activity == Activity::ADMIRE_ITEM {
            &sound_events::ENTITY_PIGLIN_ADMIRING_ITEM
        } else if activity == Activity::CELEBRATE {
            &sound_events::ENTITY_PIGLIN_CELEBRATE
        } else if Self::sees_player_holding_loved_item(piglin) {
            &sound_events::ENTITY_PIGLIN_JEALOUS
        } else if piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_REPELLENT)
        {
            &sound_events::ENTITY_PIGLIN_RETREAT
        } else {
            &sound_events::ENTITY_PIGLIN_AMBIENT
        })
    }

    fn is_near_avoid_target(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .get_memory(&memory::AVOID_TARGET)
            .is_some_and(|avoid| {
                let distance = f64::from(DESIRED_DISTANCE_FROM_ENTITY_WHEN_AVOIDING);
                avoid
                    .entity()
                    .position()
                    .distance_squared(piglin.position())
                    < distance * distance
            })
    }

    fn adult_piglins(piglin: &dyn AbstractPiglin) -> Option<LivingEntityList> {
        piglin
            .living_base()
            .brain()
            .get_memory(&memory::NEARBY_ADULT_PIGLINS)
    }

    /// Vanilla `isWearingSafeArmor`: any piece of `piglin_safe_armor`.
    pub(crate) fn is_wearing_safe_armor(entity: &dyn LivingEntity) -> bool {
        EquipmentSlot::ARMOR_SLOTS.into_iter().any(|slot| {
            entity
                .living_base()
                .equipment()
                .lock()
                .get_ref(slot)
                .item()
                .has_tag(&ItemTag::PIGLIN_SAFE_ARMOR)
        })
    }

    fn stop_walking(piglin: &PiglinEntity) {
        piglin
            .living_base()
            .brain()
            .erase_memory(&memory::WALK_TARGET);
        piglin.mob_base().navigation().lock().stop();
    }

    /// Vanilla `broadcastAngerTarget`.
    pub(crate) fn broadcast_anger_target(
        world: &World,
        piglin: &dyn AbstractPiglin,
        target: &SharedEntity,
    ) {
        let Some(adults) = Self::adult_piglins(piglin) else {
            return;
        };
        let unhuntable_hoglin = |other: &dyn AbstractPiglin| {
            target
                .downcast_ref::<HoglinEntity>()
                .is_some_and(|hoglin| !other.can_hunt() || !hoglin.can_be_hunted())
        };
        for adult in adults.iter() {
            if let Some(other) = adult.entity().as_abstract_piglin()
                && !unhuntable_hoglin(other)
            {
                Self::set_anger_target_if_closer_than_current(world, other, target);
            }
        }
    }

    /// Vanilla `broadcastUniversalAnger`.
    pub(crate) fn broadcast_universal_anger(world: &World, piglin: &dyn AbstractPiglin) {
        let Some(adults) = Self::adult_piglins(piglin) else {
            return;
        };
        for adult in adults.iter() {
            if let Some(other) = adult.entity().as_abstract_piglin()
                && let Some(player) = Self::nearest_visible_targetable_player(other)
            {
                Self::set_anger_target(world, other, &player);
            }
        }
    }

    /// Vanilla `setAngerTarget`.
    pub(crate) fn set_anger_target(
        world: &World,
        piglin: &dyn AbstractPiglin,
        target: &SharedEntity,
    ) {
        let Some(living) = target.as_living_entity() else {
            return;
        };
        if !is_entity_attackable_ignoring_line_of_sight(world, piglin, living) {
            return;
        }
        let brain = piglin.living_base().brain();
        brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        brain.set_memory_with_expiry(&memory::ANGRY_AT, target.uuid(), ANGER_DURATION);
        if target.entity_type() == &vanilla_entities::HOGLIN && piglin.can_hunt() {
            Self::dont_kill_any_more_hoglins_for_a_while(piglin);
        }
        if target.entity_type() == &vanilla_entities::PLAYER
            && world.get_game_rule(&UNIVERSAL_ANGER)
        {
            brain.set_memory_with_expiry(&memory::UNIVERSAL_ANGER, true, ANGER_DURATION);
        }
    }

    fn set_anger_target_to_nearest_targetable_player_if_found(
        world: &World,
        piglin: &dyn AbstractPiglin,
        fallback: &SharedEntity,
    ) {
        let target = Self::nearest_visible_targetable_player(piglin)
            .unwrap_or_else(|| SharedEntity::clone(fallback));
        Self::set_anger_target(world, piglin, &target);
    }

    fn set_anger_target_if_closer_than_current(
        world: &World,
        piglin: &dyn AbstractPiglin,
        new_target: &SharedEntity,
    ) {
        let current = Self::anger_target_of(world, piglin);
        let current_id = current.as_ref().map(|current| current.id());
        let nearest =
            BehaviorUtils::nearest_target(piglin, current, SharedEntity::clone(new_target));
        if current_id != Some(nearest.id()) {
            Self::set_anger_target(world, piglin, &nearest);
        }
    }

    fn anger_target_of(world: &World, piglin: &dyn AbstractPiglin) -> Option<SharedEntity> {
        let uuid = piglin.living_base().brain().get_memory(&memory::ANGRY_AT)?;
        world
            .get_entity_by_uuid(&uuid)
            .filter(|entity| entity.as_living_entity().is_some())
    }

    fn anger_target(world: &World, piglin: &PiglinEntity) -> Option<LivingEntityHandle> {
        Self::anger_target_of(world, piglin).and_then(LivingEntityHandle::new)
    }

    /// Vanilla `getNearestVisibleTargetablePlayer`.
    pub(crate) fn nearest_visible_targetable_player(
        piglin: &dyn AbstractPiglin,
    ) -> Option<SharedEntity> {
        piglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER)
            .map(|player| player.entity())
    }

    fn broadcast_retreat(piglin: &PiglinEntity, target: &SharedEntity) {
        let Some(visible) = piglin
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_ADULT_PIGLINS)
        else {
            return;
        };
        for other in visible.iter() {
            if let Some(other) = other.entity().downcast_ref::<PiglinEntity>() {
                Self::retreat_from_nearest_target(other, target);
            }
        }
    }

    fn retreat_from_nearest_target(piglin: &PiglinEntity, new_avoid_target: &SharedEntity) {
        let brain = piglin.living_base().brain();
        let remembered = |memory| {
            brain
                .get_memory(memory)
                .map(|target: LivingEntityHandle| SharedEntity::clone(target.entity()))
        };
        let nearest = BehaviorUtils::nearest_target(
            piglin,
            remembered(&memory::AVOID_TARGET),
            SharedEntity::clone(new_avoid_target),
        );
        let nearest =
            BehaviorUtils::nearest_target(piglin, remembered(&memory::ATTACK_TARGET), nearest);
        Self::set_avoid_target_and_dont_hunt_for_a_while(piglin, &nearest);
    }

    /// Vanilla `wantsToStopFleeing`.
    fn wants_to_stop_fleeing(piglin: &PiglinEntity) -> bool {
        let brain = piglin.living_base().brain();
        let Some(avoided) = brain.get_memory(&memory::AVOID_TARGET) else {
            return true;
        };
        if avoided.entity().entity_type() == &vanilla_entities::HOGLIN {
            return !Self::hoglins_outnumber_piglins(piglin);
        }
        if Self::is_zombified(avoided.entity().as_ref()) {
            return !brain.is_memory_value(&memory::NEAREST_VISIBLE_ZOMBIFIED, |zombified| {
                zombified.entity().id() == avoided.entity().id()
            });
        }
        false
    }

    fn hoglins_outnumber_piglins(piglin: &PiglinEntity) -> bool {
        let brain = piglin.living_base().brain();
        let piglins = brain
            .get_memory(&memory::VISIBLE_ADULT_PIGLIN_COUNT)
            .unwrap_or(0)
            + 1;
        let hoglins = brain
            .get_memory(&memory::VISIBLE_ADULT_HOGLIN_COUNT)
            .unwrap_or(0);
        hoglins > piglins
    }

    fn set_avoid_target_and_dont_hunt_for_a_while(piglin: &PiglinEntity, target: &SharedEntity) {
        let Some(handle) = LivingEntityHandle::new(SharedEntity::clone(target)) else {
            return;
        };
        let brain = piglin.living_base().brain();
        brain.erase_memory(&memory::ANGRY_AT);
        brain.erase_memory(&memory::ATTACK_TARGET);
        brain.erase_memory(&memory::WALK_TARGET);
        brain.set_memory_with_expiry(
            &memory::AVOID_TARGET,
            handle,
            i64::from(BehaviorUtils::sample(RETREAT_DURATION)),
        );
        Self::dont_kill_any_more_hoglins_for_a_while(piglin);
    }

    /// Vanilla `dontKillAnyMoreHoglinsForAWhile`.
    pub(crate) fn dont_kill_any_more_hoglins_for_a_while(piglin: &dyn AbstractPiglin) {
        piglin.living_base().brain().set_memory_with_expiry(
            &memory::HUNTED_RECENTLY,
            true,
            i64::from(BehaviorUtils::sample(TIME_BETWEEN_HUNTS)),
        );
    }

    fn eat(piglin: &PiglinEntity) {
        piglin.living_base().brain().set_memory_with_expiry(
            &memory::ATE_RECENTLY,
            true,
            EAT_COOLDOWN,
        );
    }

    fn random_nearby_pos(piglin: &PiglinEntity) -> DVec3 {
        land_random_pos(piglin, NEARBY_POS_HORIZONTAL, NEARBY_POS_VERTICAL)
            .unwrap_or_else(|| piglin.position())
    }

    fn has_eaten_recently(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::ATE_RECENTLY)
    }

    /// Vanilla `isIdle`.
    pub(crate) fn is_idle(piglin: &dyn AbstractPiglin) -> bool {
        piglin.living_base().brain().is_active(Activity::IDLE)
    }

    fn has_crossbow(piglin: &PiglinEntity) -> bool {
        piglin.is_holding(&mut |stack| stack.is(&vanilla_items::CROSSBOW))
    }

    fn admire_gold_item(piglin: &PiglinEntity) {
        piglin.living_base().brain().set_memory_with_expiry(
            &memory::ADMIRING_ITEM,
            true,
            ADMIRE_DURATION,
        );
    }

    fn is_admiring_item(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::ADMIRING_ITEM)
    }

    /// Vanilla `isBarterCurrency`: the `BARTERING_ITEM`, a gold ingot.
    pub(crate) fn is_barter_currency(item_stack: &ItemStack) -> bool {
        item_stack.is(&vanilla_items::GOLD_INGOT)
    }

    fn is_food(item_stack: &ItemStack) -> bool {
        item_stack.item().has_tag(&ItemTag::PIGLIN_FOOD)
    }

    fn sees_player_holding_loved_item(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_PLAYER_HOLDING_WANTED_ITEM)
    }

    fn doesnt_see_any_player_holding_loved_item(piglin: &PiglinEntity) -> bool {
        !Self::sees_player_holding_loved_item(piglin)
    }

    /// Vanilla `isPlayerHoldingLovedItem`.
    pub(crate) fn is_player_holding_loved_item(entity: &dyn LivingEntity) -> bool {
        entity.entity_type() == &vanilla_entities::PLAYER
            && entity.is_holding(&mut |stack| Self::is_loved_item(stack))
    }

    fn is_admiring_disabled(piglin: &PiglinEntity) -> bool {
        piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::ADMIRING_DISABLED)
    }

    fn was_hurt_recently(entity: &dyn LivingEntity) -> bool {
        entity
            .living_base()
            .brain()
            .has_memory_value(&memory::HURT_BY)
    }

    fn is_holding_item_in_off_hand(piglin: &PiglinEntity) -> bool {
        !piglin.equipment_in_slot(EquipmentSlot::OffHand).is_empty()
    }

    /// Vanilla `isNotHoldingLovedItemInOffHand`.
    pub(super) fn is_not_holding_loved_item_in_off_hand(piglin: &PiglinEntity) -> bool {
        let off_hand = piglin.equipment_in_slot(EquipmentSlot::OffHand);
        off_hand.is_empty() || !Self::is_loved_item(&off_hand)
    }

    /// Vanilla `isZombified`.
    pub(crate) fn is_zombified(entity: &dyn Entity) -> bool {
        let entity_type = entity.entity_type();
        entity_type == &vanilla_entities::ZOMBIFIED_PIGLIN
            || entity_type == &vanilla_entities::ZOGLIN
    }

    /// Vanilla `findNearbyAdultPiglins`.
    pub(crate) fn find_nearby_adult_piglins(body: &dyn LivingEntity) -> LivingEntityList {
        let nearby = body
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_LIVING_ENTITIES);
        let adults = nearby
            .iter()
            .flat_map(|list| list.iter())
            .filter(|entity| {
                entity
                    .entity()
                    .as_abstract_piglin()
                    .is_some_and(AbstractPiglin::is_adult)
            })
            .cloned()
            .collect();
        LivingEntityList::new(adults)
    }

    /// Whether the world lets piglins pick up loot (`mobGriefing`).
    pub(super) fn mob_griefing(world: &World) -> bool {
        world.get_game_rule(&MOB_GRIEFING)
    }
}

/// Vanilla `SetEntityLookTargetSometimes.Ticker.tickDownAndCheck`: counts down, and on
/// reaching zero restarts at a new random interval and says go.
fn tick_down_and_check(ticks: &AtomicI32) -> bool {
    let remaining = ticks.load(Ordering::Relaxed);
    if remaining > 0 {
        ticks.store(remaining - 1, Ordering::Relaxed);
        return false;
    }
    ticks.store(
        BehaviorUtils::sample(RIDE_START_INTERVAL),
        Ordering::Relaxed,
    );
    true
}
