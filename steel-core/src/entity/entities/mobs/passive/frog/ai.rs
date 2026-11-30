//! Vanilla `FrogAi`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt, sound_events, vanilla_blocks, vanilla_entities};
use steel_utils::BlockPos;
use steel_utils::value_providers::UniformIntProvider;

use super::FrogEntity;
use super::shoot_tongue::ShootTongue;
use crate::entity::ai::brain::behavior::{
    AnimalMakeLove, AnimalPanic, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils,
    CountDownCooldownTicks, Croak, FollowTemptation, GateBehavior, LongJumpMidJump,
    LongJumpToRandomPos, LookAtTargetSink, MoveToTargetSink, OrderPolicy, RandomStroll,
    RunningPolicy, SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, StartAttacking,
    StopAttackingIfTargetInvalid, TryFindLand, TryFindLandNearLiquid, TryLaySpawnOnFluidNearLand,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::ai::path::{PathType, PathfindingContext};
use crate::entity::ai::walk::WalkPathEvaluator;
use crate::entity::{Entity, LivingEntity};

const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_ON_LAND: f32 = 1.0;
const SPEED_MULTIPLIER_IN_WATER: f32 = 0.75;
/// Vanilla `FrogAi.TIME_BETWEEN_LONG_JUMPS`, in ticks.
pub(super) const TIME_BETWEEN_LONG_JUMPS: UniformIntProvider = UniformIntProvider {
    min_inclusive: 100,
    max_inclusive: 140,
};
const MAX_LONG_JUMP_HEIGHT: i32 = 2;
const MAX_LONG_JUMP_WIDTH: i32 = 4;
const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 3.571_428_8;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
/// Chance a long jump looks for a preferred landing block first.
const PREFERRED_JUMP_CHANCE: f32 = 0.5;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const LOOK_TARGET_MAX_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL_MIN: i32 = 30;
const LOOK_INTERVAL_MAX: i32 = 60;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const IDLE_FIND_LAND_RANGE: i32 = 6;
const SWIM_FIND_LAND_RANGE: i32 = 8;
const SWIM_FIND_LAND_SPEED: f32 = 1.5;
const LAY_SPAWN_FIND_LAND_RANGE: i32 = 8;
const CORE_FIRST_PRIORITY: i32 = 0;
const TONGUE_FIRST_PRIORITY: i32 = 0;
const IDLE_LOOK_PRIORITY: i32 = 0;
const IDLE_MAKE_LOVE_PRIORITY: i32 = 0;
const IDLE_TEMPT_PRIORITY: i32 = 1;
const IDLE_ATTACK_PRIORITY: i32 = 2;
const IDLE_FIND_LAND_PRIORITY: i32 = 3;
const IDLE_WANDER_PRIORITY: i32 = 4;
const IDLE_STROLL_WEIGHT: i32 = 1;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 1;
const IDLE_CROAK_WEIGHT: i32 = 3;
const IDLE_STAND_STILL_WEIGHT: i32 = 2;
const SWIM_LOOK_PRIORITY: i32 = 0;
const SWIM_TEMPT_PRIORITY: i32 = 1;
const SWIM_ATTACK_PRIORITY: i32 = 2;
const SWIM_FIND_LAND_PRIORITY: i32 = 3;
const SWIM_WANDER_PRIORITY: i32 = 5;
const SWIM_SWIM_WEIGHT: i32 = 1;
const SWIM_STROLL_WEIGHT: i32 = 1;
const SWIM_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 1;
const SWIM_STAY_IN_WATER_WEIGHT: i32 = 5;
const LAY_SPAWN_LOOK_PRIORITY: i32 = 0;
const LAY_SPAWN_ATTACK_PRIORITY: i32 = 1;
const LAY_SPAWN_FIND_LAND_PRIORITY: i32 = 2;
const LAY_SPAWN_LAY_PRIORITY: i32 = 3;
const LAY_SPAWN_WANDER_PRIORITY: i32 = 4;
const LAY_SPAWN_STROLL_WEIGHT: i32 = 2;
const LAY_SPAWN_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 1;
const LAY_SPAWN_CROAK_WEIGHT: i32 = 2;
const LAY_SPAWN_STAND_STILL_WEIGHT: i32 = 1;
const JUMP_MID_JUMP_PRIORITY: i32 = 0;
const JUMP_LEAP_PRIORITY: i32 = 1;

/// The frog's brain activities (vanilla `FrogAi`).
pub struct FrogAi;

type Boxed = Box<dyn BehaviorControl<FrogEntity>>;

impl FrogAi {
    /// Whether `item_stack` tempts frogs and tadpoles (vanilla `FrogAi.getTemptations`).
    #[must_use]
    pub fn is_temptation(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::FROG_FOOD)
    }

    /// Vanilla `FrogAi.initMemories`: delays the first long jump.
    pub(super) fn init_memories(frog: &FrogEntity) {
        frog.living_base().brain().set_memory(
            &memory::LONG_JUMP_COOLDOWN_TICKS,
            BehaviorUtils::sample(TIME_BETWEEN_LONG_JUMPS),
        );
    }

    /// Vanilla `FrogAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<FrogEntity>> {
        vec![
            Self::core_activity(),
            Self::idle_activity(),
            Self::swim_activity(),
            Self::lay_spawn_activity(),
            Self::tongue_activity(),
            Self::jump_activity(),
        ]
    }

    fn core_activity() -> ActivityData<FrogEntity> {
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
                Box::new(CountDownCooldownTicks::new(
                    &memory::LONG_JUMP_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    fn look_at_players() -> Boxed {
        Box::new(SetEntityLookTargetSometimes::create_for_type(
            &vanilla_entities::PLAYER,
            LOOK_TARGET_MAX_DISTANCE,
            LOOK_INTERVAL_MIN,
            LOOK_INTERVAL_MAX,
        ))
    }

    fn follow_temptation() -> Boxed {
        Box::new(FollowTemptation::new(|_| SPEED_MULTIPLIER_WHEN_TEMPTED))
    }

    fn start_attacking() -> Boxed {
        Box::new(StartAttacking::create(
            |ctx: &BehaviorContext<'_, FrogEntity>| Self::can_attack(ctx.body),
            |ctx: &BehaviorContext<'_, FrogEntity>| {
                ctx.brain().get_memory(&memory::NEAREST_ATTACKABLE)
            },
        ))
    }

    fn walk_to_look_target() -> Boxed {
        Box::new(SetWalkTargetFromLookTarget::create(
            SPEED_MULTIPLIER_WHEN_IDLING,
            WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
        ))
    }

    fn on_ground() -> Boxed {
        Box::new(BehaviorBuilder::trigger_if(|frog: &FrogEntity| {
            frog.on_ground()
        }))
    }

    fn not_mid_jump() -> (MemoryKey, MemoryStatus) {
        (memory::LONG_JUMP_MID_JUMP.key(), MemoryStatus::ValueAbsent)
    }

    fn idle_activity() -> ActivityData<FrogEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                IDLE_STROLL_WEIGHT,
            ),
            (Self::walk_to_look_target(), IDLE_WALK_TO_LOOK_TARGET_WEIGHT),
            (Box::new(Croak::new()), IDLE_CROAK_WEIGHT),
            (Self::on_ground(), IDLE_STAND_STILL_WEIGHT),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (IDLE_LOOK_PRIORITY, Self::look_at_players()),
                (
                    IDLE_MAKE_LOVE_PRIORITY,
                    Box::new(AnimalMakeLove::new(&vanilla_entities::FROG)),
                ),
                (IDLE_TEMPT_PRIORITY, Self::follow_temptation()),
                (IDLE_ATTACK_PRIORITY, Self::start_attacking()),
                (
                    IDLE_FIND_LAND_PRIORITY,
                    Box::new(TryFindLand::create(
                        IDLE_FIND_LAND_RANGE,
                        SPEED_MULTIPLIER_ON_LAND,
                    )),
                ),
                (
                    IDLE_WANDER_PRIORITY,
                    Box::new(GateBehavior::new(
                        vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
                        Vec::new(),
                        OrderPolicy::Shuffled,
                        RunningPolicy::RunOne,
                        wander,
                    )),
                ),
            ],
            vec![
                Self::not_mid_jump(),
                (memory::IS_IN_WATER.key(), MemoryStatus::ValueAbsent),
            ],
            Vec::new(),
        )
    }

    fn swim_activity() -> ActivityData<FrogEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::swim(SPEED_MULTIPLIER_IN_WATER)),
                SWIM_SWIM_WEIGHT,
            ),
            (
                Box::new(RandomStroll::stroll_from_water(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    true,
                )),
                SWIM_STROLL_WEIGHT,
            ),
            (Self::walk_to_look_target(), SWIM_WALK_TO_LOOK_TARGET_WEIGHT),
            (
                Box::new(BehaviorBuilder::trigger_if(|frog: &FrogEntity| {
                    frog.is_in_water()
                })),
                SWIM_STAY_IN_WATER_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::SWIM,
            vec![
                (SWIM_LOOK_PRIORITY, Self::look_at_players()),
                (SWIM_TEMPT_PRIORITY, Self::follow_temptation()),
                (SWIM_ATTACK_PRIORITY, Self::start_attacking()),
                (
                    SWIM_FIND_LAND_PRIORITY,
                    Box::new(TryFindLand::create(
                        SWIM_FIND_LAND_RANGE,
                        SWIM_FIND_LAND_SPEED,
                    )),
                ),
                (
                    SWIM_WANDER_PRIORITY,
                    Box::new(GateBehavior::new(
                        vec![(memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent)],
                        Vec::new(),
                        OrderPolicy::Ordered,
                        RunningPolicy::TryAll,
                        wander,
                    )),
                ),
            ],
            vec![
                Self::not_mid_jump(),
                (memory::IS_IN_WATER.key(), MemoryStatus::ValuePresent),
            ],
            Vec::new(),
        )
    }

    fn lay_spawn_activity() -> ActivityData<FrogEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                LAY_SPAWN_STROLL_WEIGHT,
            ),
            (
                Self::walk_to_look_target(),
                LAY_SPAWN_WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (Box::new(Croak::new()), LAY_SPAWN_CROAK_WEIGHT),
            (Self::on_ground(), LAY_SPAWN_STAND_STILL_WEIGHT),
        ];
        ActivityData::from_priority_pairs(
            Activity::LAY_SPAWN,
            vec![
                (LAY_SPAWN_LOOK_PRIORITY, Self::look_at_players()),
                (LAY_SPAWN_ATTACK_PRIORITY, Self::start_attacking()),
                (
                    LAY_SPAWN_FIND_LAND_PRIORITY,
                    Box::new(TryFindLandNearLiquid::create(
                        LAY_SPAWN_FIND_LAND_RANGE,
                        SPEED_MULTIPLIER_WHEN_IDLING,
                        FluidTag::FROG_TRIES_TO_FIND_LAND_NEAR,
                    )),
                ),
                (
                    LAY_SPAWN_LAY_PRIORITY,
                    Box::new(TryLaySpawnOnFluidNearLand::create(
                        &vanilla_blocks::FROGSPAWN,
                    )),
                ),
                (
                    LAY_SPAWN_WANDER_PRIORITY,
                    Box::new(GateBehavior::run_one(wander)),
                ),
            ],
            vec![
                Self::not_mid_jump(),
                (memory::IS_PREGNANT.key(), MemoryStatus::ValuePresent),
            ],
            Vec::new(),
        )
    }

    fn jump_activity() -> ActivityData<FrogEntity> {
        ActivityData::from_priority_pairs(
            Activity::LONG_JUMP,
            vec![
                (
                    JUMP_MID_JUMP_PRIORITY,
                    Box::new(LongJumpMidJump::new(
                        TIME_BETWEEN_LONG_JUMPS,
                        &sound_events::ENTITY_FROG_STEP,
                    )),
                ),
                (
                    JUMP_LEAP_PRIORITY,
                    Box::new(LongJumpToRandomPos::to_preferred_block(
                        TIME_BETWEEN_LONG_JUMPS,
                        MAX_LONG_JUMP_HEIGHT,
                        MAX_LONG_JUMP_WIDTH,
                        MAX_JUMP_VELOCITY_MULTIPLIER,
                        |_| &sound_events::ENTITY_FROG_LONG_JUMP,
                        BlockTag::FROG_PREFER_JUMP_TO,
                        PREFERRED_JUMP_CHANCE,
                        Self::is_acceptable_landing_spot,
                    )),
                ),
            ],
            vec![
                (memory::TEMPTING_PLAYER.key(), MemoryStatus::ValueAbsent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
                (
                    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::IS_IN_WATER.key(), MemoryStatus::ValueAbsent),
            ],
            Vec::new(),
        )
    }

    fn tongue_activity() -> ActivityData<FrogEntity> {
        ActivityData::with_erased_memory(
            Activity::TONGUE,
            TONGUE_FIRST_PRIORITY,
            vec![
                Box::new(StopAttackingIfTargetInvalid::create(
                    |_: &BehaviorContext<'_, FrogEntity>, _: &LivingEntityHandle| false,
                )),
                Box::new(ShootTongue::new(
                    &sound_events::ENTITY_FROG_TONGUE,
                    &sound_events::ENTITY_FROG_EAT,
                )),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    /// Whether a frog may long-jump onto `target_pos`: out of fluid, and either a
    /// preferred jump block, an open trapdoor-free spot or vanilla's default landing.
    fn is_acceptable_landing_spot(body: &FrogEntity, target_pos: BlockPos) -> bool {
        let Some(world) = body.level() else {
            return false;
        };
        let below = target_pos.below();
        let fluid_free = |pos: BlockPos| world.get_block_state(pos).get_fluid_state().is_empty();
        if !fluid_free(target_pos) || !fluid_free(below) || !fluid_free(target_pos.above()) {
            return false;
        }

        let state = world.get_block_state(target_pos);
        let state_below = world.get_block_state(below);
        if state.get_block().has_tag(&BlockTag::FROG_PREFER_JUMP_TO)
            || state_below
                .get_block()
                .has_tag(&BlockTag::FROG_PREFER_JUMP_TO)
        {
            return true;
        }

        let mut context = PathfindingContext::new(world.as_ref(), body.block_position());
        let path_type = WalkPathEvaluator::path_type_static(&mut context, target_pos);
        let path_type_below = WalkPathEvaluator::path_type_static(&mut context, below);
        if path_type == PathType::Trapdoor
            || state.is_air() && path_type_below == PathType::Trapdoor
        {
            return true;
        }
        LongJumpToRandomPos::default_acceptable_landing_spot(body, target_pos)
    }

    /// Frogs leave prey alone while breeding.
    fn can_attack(frog: &FrogEntity) -> bool {
        !BehaviorUtils::is_breeding(frog)
    }

    /// Vanilla `FrogAi.updateActivity`.
    pub(super) fn update_activity(frog: &FrogEntity) {
        frog.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[
                Activity::TONGUE,
                Activity::LAY_SPAWN,
                Activity::LONG_JUMP,
                Activity::SWIM,
                Activity::IDLE,
            ]);
    }
}
