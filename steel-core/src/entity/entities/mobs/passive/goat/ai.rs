//! Vanilla `GoatAi`.

use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::random::Random;
use steel_utils::value_providers::UniformIntProvider;

use super::GoatEntity;
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, BehaviorControl, CountDownCooldownTicks,
    DoNothing, FollowTemptation, GateBehavior, LongJumpMidJump, LongJumpToRandomPos,
    LookAtTargetSink, MoveToTargetSink, PrepareRamNearestTarget, RamTarget, RandomStroll,
    SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, Swim,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{AgeableMob, LivingEntity as _};

/// Vanilla `RAM_PREPARE_TIME`: a goat lines up this long before charging, in ticks.
pub const RAM_PREPARE_TIME: i32 = 20;
/// Vanilla `RAM_MAX_DISTANCE`: a ram starts at most this far from its target, in blocks.
pub const RAM_MAX_DISTANCE: i32 = 7;
/// Vanilla `RAM_MIN_DISTANCE`: a ram starts at least this far from its target, in blocks.
pub const RAM_MIN_DISTANCE: i32 = 4;
/// Vanilla `GoatAi.ADULT_FOLLOW_RANGE`, in blocks.
const ADULT_FOLLOW_RANGE: UniformIntProvider = UniformIntProvider {
    min_inclusive: 5,
    max_inclusive: 16,
};
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_PREPARING_TO_RAM: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_RAMMING: f32 = 3.0;
/// Vanilla `TIME_BETWEEN_LONG_JUMPS`, in ticks.
const TIME_BETWEEN_LONG_JUMPS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 600,
    max_inclusive: 1200,
};
/// Vanilla `MAX_LONG_JUMP_HEIGHT` and `MAX_LONG_JUMP_WIDTH`, in blocks.
pub const MAX_LONG_JUMP_HEIGHT: i32 = 5;
pub const MAX_LONG_JUMP_WIDTH: i32 = 5;
/// Vanilla `MAX_JUMP_VELOCITY_MULTIPLIER`.
pub const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 3.571_428_8;
/// Vanilla `TIME_BETWEEN_RAMS`, in ticks.
const TIME_BETWEEN_RAMS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 600,
    max_inclusive: 6000,
};
/// Vanilla `TIME_BETWEEN_RAMS_SCREAMER`, in ticks.
const TIME_BETWEEN_RAMS_SCREAMER: UniformIntProvider = UniformIntProvider {
    min_inclusive: 100,
    max_inclusive: 300,
};
/// Vanilla `ADULT_RAM_KNOCKBACK_FORCE` and `BABY_RAM_KNOCKBACK_FORCE`.
pub const ADULT_RAM_KNOCKBACK_FORCE: f32 = 2.5;
pub const BABY_RAM_KNOCKBACK_FORCE: f32 = 1.0;
/// Vanilla `Swim(0.8F)`: the chance to jump each tick while swimming.
const SWIM_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const IDLE_MIN_DURATION: i32 = 30;
const IDLE_MAX_DURATION: i32 = 60;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_LOOK_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 0;
const IDLE_TEMPTED_PRIORITY: i32 = 1;
const IDLE_FOLLOW_ADULT_PRIORITY: i32 = 2;
const IDLE_WANDER_PRIORITY: i32 = 3;
const LONG_JUMP_MID_JUMP_PRIORITY: i32 = 0;
const LONG_JUMP_PRIORITY: i32 = 1;
const RAM_PRIORITY: i32 = 0;
const PREPARE_RAM_PRIORITY: i32 = 1;
const STROLL_WEIGHT: i32 = 2;
const WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const STAY_PUT_WEIGHT: i32 = 1;

type Boxed = Box<dyn BehaviorControl<GoatEntity>>;

/// The goat's brain activities (vanilla `GoatAi`).
pub(super) struct GoatAi;

impl GoatAi {
    /// Vanilla `initMemories`: a new goat waits before its first long jump and ram.
    pub(super) fn init_memories(body: &GoatEntity, random: &mut impl Random) {
        let brain = body.living_base().brain();
        brain.set_memory(
            &memory::LONG_JUMP_COOLDOWN_TICKS,
            TIME_BETWEEN_LONG_JUMPS.sample(random),
        );
        brain.set_memory(
            &memory::RAM_COOLDOWN_TICKS,
            TIME_BETWEEN_RAMS.sample(random),
        );
    }

    /// Vanilla `GoatAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<GoatEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::long_jump_activity(),
            Self::ram_activity(),
        ]
    }

    fn core_activity() -> ActivityData<GoatEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_CHANCE)),
                Box::new(AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TEMPTATION_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(
                    &memory::LONG_JUMP_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(&memory::RAM_COOLDOWN_TICKS)),
            ],
        )
    }

    /// Vanilla's idle `RunOne`: stroll, walk to what it looks at or stay put.
    fn wander_behaviors() -> Vec<(Boxed, i32)> {
        vec![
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
                Box::new(DoNothing::new(IDLE_MIN_DURATION, IDLE_MAX_DURATION)),
                STAY_PUT_WEIGHT,
            ),
        ]
    }

    fn idle_activity() -> ActivityData<GoatEntity> {
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (
                    IDLE_LOOK_PRIORITY,
                    Box::new(SetEntityLookTargetSometimes::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_TARGET_MAX_DISTANCE,
                        LOOK_INTERVAL_MIN,
                        LOOK_INTERVAL_MAX,
                    )) as Boxed,
                ),
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::new(&vanilla_entities::GOAT)),
                ),
                (
                    IDLE_TEMPTED_PRIORITY,
                    Box::new(FollowTemptation::new(|_| SPEED_MULTIPLIER_WHEN_TEMPTED)),
                ),
                (
                    IDLE_FOLLOW_ADULT_PRIORITY,
                    Box::new(BabyFollowAdult::create(
                        ADULT_FOLLOW_RANGE,
                        SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::run_one(Self::wander_behaviors())),
                ),
            ],
            vec![
                (memory::RAM_COOLDOWN_TICKS.key(), MemoryStatus::ValuePresent),
                (
                    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValuePresent,
                ),
            ],
            Vec::new(),
        )
    }

    fn long_jump_sound(goat: &GoatEntity) -> SoundEventRef {
        if goat.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_LONG_JUMP
        } else {
            &sound_events::ENTITY_GOAT_LONG_JUMP
        }
    }

    fn long_jump_activity() -> ActivityData<GoatEntity> {
        ActivityData::from_priority_pairs(
            Activity::LONG_JUMP,
            vec![
                (
                    LONG_JUMP_MID_JUMP_PRIORITY,
                    Box::new(LongJumpMidJump::new(
                        TIME_BETWEEN_LONG_JUMPS,
                        &sound_events::ENTITY_GOAT_STEP,
                    )) as Boxed,
                ),
                (
                    LONG_JUMP_PRIORITY,
                    Box::new(LongJumpToRandomPos::new(
                        TIME_BETWEEN_LONG_JUMPS,
                        MAX_LONG_JUMP_HEIGHT,
                        MAX_LONG_JUMP_WIDTH,
                        MAX_JUMP_VELOCITY_MULTIPLIER,
                        Self::long_jump_sound,
                        LongJumpToRandomPos::default_acceptable_landing_spot,
                    )),
                ),
            ],
            vec![
                (memory::TEMPTING_PLAYER.key(), MemoryStatus::ValueAbsent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (
                    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
            ],
            Vec::new(),
        )
    }

    /// Vanilla `RAM_TARGET_CONDITIONS`: anything attackable but goats, and armor stands
    /// only with mob griefing on, inside the world border.
    fn ram_target_conditions() -> TargetingConditions {
        TargetingConditions::for_combat().selector(|target, world| {
            target.entity_type() != &vanilla_entities::GOAT
                && (world.get_game_rule(&MOB_GRIEFING)
                    || target.entity_type() != &vanilla_entities::ARMOR_STAND)
                && world
                    .world_border_snapshot()
                    .is_within_bounds(target.bounding_box())
        })
    }

    fn time_between_rams(goat: &GoatEntity) -> UniformIntProvider {
        if goat.is_screaming_goat() {
            TIME_BETWEEN_RAMS_SCREAMER
        } else {
            TIME_BETWEEN_RAMS
        }
    }

    fn ram_knockback_force(goat: &GoatEntity) -> f64 {
        f64::from(if AgeableMob::is_baby(goat) {
            BABY_RAM_KNOCKBACK_FORCE
        } else {
            ADULT_RAM_KNOCKBACK_FORCE
        })
    }

    fn ram_impact_sound(goat: &GoatEntity) -> SoundEventRef {
        if goat.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_RAM_IMPACT
        } else {
            &sound_events::ENTITY_GOAT_RAM_IMPACT
        }
    }

    fn prepare_ram_sound(goat: &GoatEntity) -> SoundEventRef {
        if goat.is_screaming_goat() {
            &sound_events::ENTITY_GOAT_SCREAMING_PREPARE_RAM
        } else {
            &sound_events::ENTITY_GOAT_PREPARE_RAM
        }
    }

    fn ram_activity() -> ActivityData<GoatEntity> {
        ActivityData::from_priority_pairs(
            Activity::RAM,
            vec![
                (
                    RAM_PRIORITY,
                    Box::new(RamTarget::new(
                        Self::time_between_rams,
                        Self::ram_target_conditions(),
                        SPEED_MULTIPLIER_WHEN_RAMMING,
                        Self::ram_knockback_force,
                        Self::ram_impact_sound,
                        |_| &sound_events::ENTITY_GOAT_HORN_BREAK,
                    )) as Boxed,
                ),
                (
                    PREPARE_RAM_PRIORITY,
                    Box::new(PrepareRamNearestTarget::new(
                        |goat: &GoatEntity| Self::time_between_rams(goat).min_inclusive,
                        RAM_MIN_DISTANCE,
                        RAM_MAX_DISTANCE,
                        SPEED_MULTIPLIER_WHEN_PREPARING_TO_RAM,
                        Self::ram_target_conditions(),
                        RAM_PREPARE_TIME,
                        Self::prepare_ram_sound,
                    )),
                ),
            ],
            vec![
                (memory::TEMPTING_PLAYER.key(), MemoryStatus::ValueAbsent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::RAM_COOLDOWN_TICKS.key(), MemoryStatus::ValueAbsent),
            ],
            Vec::new(),
        )
    }

    /// Vanilla `GoatAi.updateActivity`.
    pub(super) fn update_activity(body: &GoatEntity) {
        body.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[
                Activity::RAM,
                Activity::LONG_JUMP,
                Activity::IDLE,
            ]);
    }
}
