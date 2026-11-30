//! Vanilla `PiglinBrute` and `PiglinBruteAi`: the bastion's axe-wielding guard.

use std::sync::Weak;
use std::sync::atomic::AtomicI32;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PiglinBruteEntityData;
use steel_registry::{sound_events, vanilla_entities, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, GlobalPos};

use super::ai::PiglinAi;
use super::init_abstract_piglin;
use super::sensor::piglin_brute_specific_sensor;
use crate::entity::ai::brain::behavior::{
    BehaviorContext, BehaviorControl, DoNothing, GateBehavior, InteractWith, InteractWithDoor,
    LookAtTargetSink, MeleeAttack, MoveToTargetSink, RandomStroll, SetEntityLookTarget,
    SetLookAndInteract, SetWalkTargetFromAttackTargetIfTargetOutOfReach, StartAttacking,
    StopAttackingIfTargetInvalid, StopBeingAngryIfTargetDead, StrollAroundPoi, StrollToPoi,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::ai::brain::sensing::{SensorType, is_entity_attackable_ignoring_line_of_sight};
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractPiglin, DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose,
    EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster,
    PathfinderMob, SharedEntity, SpawnGroupData, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

const XP_REWARD: i32 = 20;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
/// Vanilla `PiglinBruteAi` constants.
const MELEE_ATTACK_COOLDOWN: i32 = 20;
const ACTIVITY_SOUND_LIKELIHOOD_PER_TICK: f32 = 0.0125;
const MAX_LOOK_DIST: f32 = 8.0;
const INTERACTION_RANGE: i32 = 8;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.6;
const HOME_CLOSE_ENOUGH_DISTANCE: i32 = 2;
const HOME_TOO_FAR_DISTANCE: i32 = 100;
const HOME_STROLL_AROUND_DISTANCE: i32 = 5;
const INTERACT_STOP_DISTANCE: i32 = 2;
const LOOK_AT_PLAYER_INTERACT_RANGE: i32 = 4;
const DO_NOTHING_MIN: i32 = 30;
const DO_NOTHING_MAX: i32 = 60;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const CHASE_SPEED: f32 = 1.0;
const CORE_PRIORITY: i32 = 0;
const ACTIVITY_PRIORITY: i32 = 10;
const STROLL_WEIGHT: i32 = 2;
const DEFAULT_WEIGHT: i32 = 1;

static BRAIN_SENSORS: [SensorType<PiglinBruteEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::nearest_items(),
    SensorType::hurt_by(),
    piglin_brute_specific_sensor(),
];
static BRAIN_MEMORIES: [memory::MemoryKey; 1] = [memory::NEAREST_VISIBLE_ADULT_PIGLINS.key()];
static BRAIN_PROVIDER: BrainProvider<PiglinBruteEntity> = BrainProvider::with_memories(
    &BRAIN_MEMORIES,
    &BRAIN_SENSORS,
    PiglinBruteEntity::activities,
);

type Boxed = Box<dyn BehaviorControl<PiglinBruteEntity>>;

/// A piglin brute.
#[entity_behavior(class = "PiglinBrute")]
pub struct PiglinBruteEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<PiglinBruteEntityData>,
    time_in_overworld: AtomicI32,
}

// SAFETY: The owner-scoped type key uniquely identifies PiglinBruteEntity.
unsafe impl DowncastType for PiglinBruteEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/piglin_brute");
}

impl PiglinBruteEntity {
    /// Creates a new piglin brute.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved piglin brute.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        init_abstract_piglin(&mob_base);
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = PiglinBruteEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let brute = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            time_in_overworld: AtomicI32::new(0),
        };
        BRAIN_PROVIDER.make_brain(brute.living_base.brain());
        brute
    }

    /// Vanilla `PiglinBruteAi.getActivities`.
    fn activities() -> Vec<ActivityData<Self>> {
        vec![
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
                    Box::new(StopBeingAngryIfTargetDead::create()),
                ],
            ),
            Self::idle_activity(),
            Self::fight_activity(),
        ]
    }

    fn idle_activity() -> ActivityData<Self> {
        let looks: Vec<(Boxed, i32)> = vec![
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
                Box::new(SetEntityLookTarget::create_for_type(
                    &vanilla_entities::PIGLIN_BRUTE,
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
            (
                Box::new(DoNothing::new(DO_NOTHING_MIN, DO_NOTHING_MAX)),
                DEFAULT_WEIGHT,
            ),
        ];
        let moves: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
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
                Box::new(InteractWith::of(
                    &vanilla_entities::PIGLIN_BRUTE,
                    INTERACTION_RANGE,
                    &memory::INTERACTION_TARGET,
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    INTERACT_STOP_DISTANCE,
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(StrollToPoi::create(
                    &memory::HOME,
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    HOME_CLOSE_ENOUGH_DISTANCE,
                    HOME_TOO_FAR_DISTANCE,
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(StrollAroundPoi::create(
                    &memory::HOME,
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    HOME_STROLL_AROUND_DISTANCE,
                )),
                STROLL_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(DO_NOTHING_MIN, DO_NOTHING_MAX)),
                DEFAULT_WEIGHT,
            ),
        ];
        ActivityData::create(
            Activity::IDLE,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(StartAttacking::create(
                    |_: &BehaviorContext<'_, Self>| true,
                    |ctx: &BehaviorContext<'_, Self>| {
                        Self::find_nearest_valid_attack_target(ctx.world, ctx.body)
                    },
                )),
                Box::new(GateBehavior::run_one(looks)),
                Box::new(GateBehavior::run_one(moves)),
                Box::new(SetLookAndInteract::create(
                    &vanilla_entities::PLAYER,
                    LOOK_AT_PLAYER_INTERACT_RANGE,
                )),
            ],
        )
    }

    fn fight_activity() -> ActivityData<Self> {
        ActivityData::with_erased_memory(
            Activity::FIGHT,
            ACTIVITY_PRIORITY,
            vec![
                Box::new(StopAttackingIfTargetInvalid::create(
                    |ctx: &BehaviorContext<'_, Self>, target: &LivingEntityHandle| {
                        Self::find_nearest_valid_attack_target(ctx.world, ctx.body)
                            .is_none_or(|nearest| nearest.entity().id() != target.entity().id())
                    },
                )),
                Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReach::create(
                    CHASE_SPEED,
                )),
                Box::new(MeleeAttack::create(|_| true, MELEE_ATTACK_COOLDOWN)),
            ],
            memory::ATTACK_TARGET.key(),
        )
    }

    /// Vanilla `findNearestValidAttackTarget`: whom it is angry at, else a player, else
    /// its nemesis.
    fn find_nearest_valid_attack_target(world: &World, brute: &Self) -> Option<LivingEntityHandle> {
        let brain = brute.living_base.brain();
        if let Some(uuid) = brain.get_memory(&memory::ANGRY_AT)
            && let Some(angry_at) = world.get_entity_by_uuid(&uuid)
            && let Some(living) = angry_at.as_living_entity()
            && is_entity_attackable_ignoring_line_of_sight(world, brute, living)
        {
            return LivingEntityHandle::new(angry_at);
        }
        brain
            .get_memory(&memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER)
            .map(LivingEntityHandle::from)
            .or_else(|| brain.get_memory(&memory::NEAREST_VISIBLE_NEMESIS))
    }

    /// Vanilla `updateActivity`.
    fn update_activity(&self) {
        let brain = self.living_base.brain();
        let old_activity = brain.active_non_core_activity();
        brain.set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
        if brain.active_non_core_activity() != old_activity {
            self.play_activity_sound();
        }
        self.set_aggressive(brain.has_memory_value(&memory::ATTACK_TARGET));
    }

    /// Vanilla `playActivitySound`: an angry grunt while fighting.
    fn play_activity_sound(&self) {
        if self.living_base.brain().active_non_core_activity() == Some(Activity::FIGHT) {
            self.make_sound(Some(&sound_events::ENTITY_PIGLIN_BRUTE_ANGRY));
        }
    }
}

impl AbstractPiglin for PiglinBruteEntity {
    fn time_in_overworld(&self) -> &AtomicI32 {
        &self.time_in_overworld
    }

    fn can_hunt(&self) -> bool {
        false
    }

    fn is_immune_to_zombification(&self) -> bool {
        *self
            .entity_data
            .lock()
            .abstract_piglin
            .immune_to_zombification
            .get()
    }

    fn set_immune_to_zombification(&self, immune: bool) {
        self.entity_data
            .lock()
            .abstract_piglin
            .immune_to_zombification
            .set(immune);
    }

    fn play_converted_sound(&self) {
        self.make_sound(Some(
            &sound_events::ENTITY_PIGLIN_BRUTE_CONVERTED_TO_ZOMBIFIED,
        ));
    }
}

impl DefaultEntityPush for PiglinBruteEntity {}

impl Entity for PiglinBruteEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.entity_type
            .dimensions
            .scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_PIGLIN_BRUTE_STEP,
            STEP_VOLUME,
            STEP_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_abstract_piglin(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_abstract_piglin(nbt);
    }
}

impl LivingEntity for PiglinBruteEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    /// Vanilla `hurtServer`: strikes back at anything but other piglins.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let was_hurt = self.default_hurt_server(world, source, amount);
        if was_hurt
            && let Some(attacker) = source.causing_entity()
            && attacker.as_living_entity().is_some()
            && attacker.as_abstract_piglin().is_none()
        {
            PiglinAi::maybe_retaliate(world, self, attacker);
        }
        was_hurt
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PIGLIN_BRUTE_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PIGLIN_BRUTE_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for PiglinBruteEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `getTarget`: the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()))
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        self.update_activity();
        if rand::random::<f32>() < ACTIVITY_SOUND_LIKELIHOOD_PER_TICK {
            self.play_activity_sound();
        }
        self.tick_piglin_conversion(&world);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PIGLIN_BRUTE_AMBIENT)
    }

    /// Vanilla `AbstractPiglin.playAmbientSound`: only while idle.
    fn play_ambient_sound(&self) {
        if PiglinAi::is_idle(self) {
            self.make_sound(self.ambient_sound());
        }
    }

    /// Vanilla `wantsToPickUp`: only golden axes.
    fn wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        item_stack.is(&vanilla_items::GOLDEN_AXE) && self.can_hold_item(item_stack)
    }

    /// Vanilla `populateDefaultEquipmentSlots`: a golden axe.
    fn populate_default_equipment_slots(&self, _difficulty: DifficultyInstance) {
        self.living_base.equipment().lock().set(
            EquipmentSlot::MainHand,
            ItemStack::new(&vanilla_items::GOLDEN_AXE),
        );
    }

    /// Vanilla `finalizeSpawn`: it guards the spot it spawned on.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if let Some(world) = self.level() {
            self.living_base.brain().set_memory(
                &memory::HOME,
                GlobalPos::new(world.key.clone(), self.block_position()),
            );
        }
        self.populate_default_equipment_slots(difficulty);
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }
}

impl Monster for PiglinBruteEntity {}

impl PathfinderMob for PiglinBruteEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        self.get_walk_target_value_monster(pos, level)
    }
}
