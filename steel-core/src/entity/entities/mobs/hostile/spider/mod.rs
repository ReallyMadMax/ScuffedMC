//! Vanilla `Spider`: climbs walls, ignores cobwebs and poison, and only hunts in the
//! dark. One in a hundred spawns with a skeleton riding it.

mod cave_spider;
mod goals;
#[cfg(test)]
mod tests;

pub use cave_spider::CaveSpiderEntity;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityAttachment, EntityDimensions, EntityTypeRef};
use steel_registry::mob_effect::MobEffectRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SpiderEntityData;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_entities, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use self::goals::{SpiderAttackGoal, SpiderTargetGoal};
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LeapAtTargetGoal, LookAtPlayerGoal,
    NearestAttackableTargetGoal, RandomLookAroundGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ArmadilloEntity, SkeletonEntity};
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, MobEffectInstance, Monster,
    PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, SpiderEffectsGroupData, next_entity_id,
    sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};
use steel_utils::Downcast as _;

const DEFAULT_STEP_HEIGHT: f32 = 0.6;
/// The climbing bit of the synced `flags` byte.
const CLIMBING_FLAG: i8 = 1;
/// Vanilla `random.nextInt(100) == 0`: one spawn in a hundred brings a skeleton rider.
const JOCKEY_ROLL: u32 = 100;
/// Vanilla `SPIDER_SPECIAL_EFFECT_CHANCE`, scaled by the special multiplier on hard.
const SPECIAL_EFFECT_CHANCE: f32 = 0.1;
const SPECIAL_EFFECT_ROLL: i32 = 5;
/// A rider no wider than the spider sits this high (times the scale).
const NARROW_VEHICLE_ATTACHMENT_Y: f64 = 0.3125;

const AVOID_ARMADILLO_DISTANCE: f32 = 6.0;
const AVOID_WALK_SPEED: f64 = 1.0;
const AVOID_SPRINT_SPEED: f64 = 1.2;
const LEAP_Y: f32 = 0.4;
const STROLL_SPEED: f64 = 0.8;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const STEP_SOUND_VOLUME: f32 = 0.15;

/// Vanilla `SpiderEffectsGroupData.setRandomEffect` for a `nextInt(5)` roll.
pub(crate) fn spider_effect(selection: i32) -> MobEffectRef {
    match selection {
        ..=1 => vanilla_mob_effects::SPEED,
        2 => vanilla_mob_effects::STRENGTH,
        3 => vanilla_mob_effects::REGENERATION,
        _ => vanilla_mob_effects::INVISIBILITY,
    }
}

/// Vanilla `Spider.registerGoals`, shared with the cave spider.
fn register_spider_goals(mob_base: &MobBase) {
    {
        let mut goals = mob_base.goal_selector().lock();
        goals.add_goal(1, FloatGoal::new(mob_base));
        goals.add_goal(
            2,
            AvoidEntityGoal::with_selector(
                AVOID_ARMADILLO_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _| {
                    target
                        .downcast_ref::<ArmadilloEntity>()
                        .is_some_and(|armadillo| !armadillo.is_scared())
                },
            ),
        );
        goals.add_goal(3, LeapAtTargetGoal::new(LEAP_Y));
        goals.add_goal(4, SpiderAttackGoal::new());
        goals.add_goal(5, WaterAvoidingRandomStrollGoal::new(STROLL_SPEED));
        goals.add_goal(6, LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE));
        goals.add_goal(6, RandomLookAroundGoal::new());
    }
    {
        let mut targets = mob_base.target_selector().lock();
        targets.add_goal(1, HurtByTargetGoal::new());
        targets.add_goal(
            2,
            SpiderTargetGoal::new(NearestAttackableTargetGoal::new_for_players(
                true,
                |_, _| true,
            )),
        );
        targets.add_goal(
            3,
            SpiderTargetGoal::new(NearestAttackableTargetGoal::new(true, |target, _| {
                target.entity_type() == &vanilla_entities::IRON_GOLEM
            })),
        );
    }
}

/// Implements the vanilla `Spider` methods both spiders share. The struct needs the
/// fields `base`, `entity_type`, `living_base`, `mob_base` and `entity_data` (a `SyncMutex`
/// of generated entity data with a `spider` layer); `$vehicle_y` is the riding height on a
/// vehicle no wider than the spider.
macro_rules! spider_entity {
    (
        $ty:ty, $vehicle_y:expr;
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        mob { $($mob:tt)* }
    ) => {
impl $ty {
    /// Vanilla `isClimbing`.
    pub fn is_climbing(&self) -> bool {
        *self.entity_data.lock().spider().flags.get() & CLIMBING_FLAG != 0
    }

    /// Vanilla `setClimbing`.
    pub fn set_climbing(&self, climbing: bool) {
        let mut data = self.entity_data.lock();
        let flags = *data.spider().flags.get();
        data.spider_mut().flags.set(if climbing {
            flags | CLIMBING_FLAG
        } else {
            flags & !CLIMBING_FLAG
        });
    }

    /// The end of vanilla `Spider.tick`: a spider pressing against a wall climbs it.
    pub fn update_climbing(&self) {
        self.set_climbing(self.horizontal_collision());
    }

}

impl DefaultEntityPush for $ty {}

impl Entity for $ty {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.update_climbing();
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

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
    }

    fn sound_source(&self) -> SoundSource {
        Monster::sound_source_monster(self)
    }

    fn fall_sounds(&self) -> (SoundEventRef, SoundEventRef) {
        Monster::fall_sounds_monster(self)
    }

    fn swim_sound(&self) -> SoundEventRef {
        Monster::swim_sound_monster(self)
    }

    fn swim_splash_sound(&self) -> SoundEventRef {
        Monster::swim_splash_sound_monster(self)
    }

    fn play_step_sound(&self, _pos: BlockPos, _state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_SPIDER_STEP, STEP_SOUND_VOLUME, 1.0);
    }

    /// Vanilla `Spider.onClimbable`: a climbing spider climbs whatever it touches.
    fn on_climbable(&self) -> bool {
        self.is_climbing()
    }

    /// Vanilla `Spider.makeStuckInBlock`: cobwebs never slow it.
    fn make_stuck_in_block(&self, state: BlockStateId, speed_multiplier: DVec3) {
        if state.get_block() != &vanilla_blocks::COBWEB {
            self.default_make_stuck_in_block(state, speed_multiplier);
        }
    }

    /// Vanilla `Spider.getVehicleAttachmentPoint`: a spider rides low on a vehicle no
    /// wider than itself.
    fn vehicle_attachment_point(&self, vehicle: &dyn Entity) -> DVec3 {
        if vehicle.base().dimensions().width <= self.base.dimensions().width {
            return DVec3::new(
                0.0,
                $vehicle_y * f64::from(LivingEntity::get_scale(self)),
                0.0,
            );
        }
        let dimensions = self.base.dimensions();
        dimensions.attachments.get_clamped(
            EntityAttachment::Vehicle,
            0,
            self.rotation().0,
            dimensions,
        )
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
    }

    $($entity)*
}

impl LivingEntity for $ty {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SPIDER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SPIDER_DEATH)
    }

    /// Vanilla `Spider.canBeAffected`: poison never takes.
    fn can_be_affected(&self, effect: &MobEffectInstance) -> bool {
        effect.effect() != vanilla_mob_effects::POISON && self.default_can_be_affected(effect)
    }

    fn should_drop_experience(&self) -> bool {
        Monster::should_drop_experience_monster(self)
    }

    fn should_drop_loot(&self, world: &World) -> bool {
        Monster::should_drop_loot_monster(self, world)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Monster::monster_ai_step(self, entity)
    }

    $($living)*
}

impl Mob for $ty {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SPIDER_AMBIENT)
    }

    $($mob)*
}

impl Monster for $ty {}

impl PathfinderMob for $ty {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        Monster::get_walk_target_value_monster(self, pos, level)
    }
}
    };
}

pub(super) use spider_entity;

/// Vanilla `Spider`.
#[entity_behavior(class = "Spider", spawn_rule)]
pub struct SpiderEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<SpiderEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SpiderEntity.
unsafe impl DowncastType for SpiderEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/spider");
}

impl SpiderEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new spider.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved spider.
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
        mob_base.navigation().lock().set_wall_climber(true);
        let mut entity_data = SpiderEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_spider_goals(&mob_base);

        let spider = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
        };
        spider.set_xp_reward(spider.default_xp_reward_monster());
        spider
    }

    /// The jockey part of vanilla `Spider.finalizeSpawn`: a skeleton, finalized with the
    /// same reason, that rides this spider once it is added to the world.
    pub(crate) fn spawn_skeleton_jockey(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
    ) {
        let world = level.get_level();
        let skeleton = Arc::new(SkeletonEntity::new(
            &vanilla_entities::SKELETON,
            next_entity_id(),
            self.position(),
            Arc::downgrade(&world),
        ));
        skeleton.set_rotation((self.rotation().0, 0.0));
        let _ = skeleton.finalize_spawn(level, difficulty, spawn_reason, None);
        self.base.queue_spawn_passenger(skeleton);
    }

    /// Vanilla `Spider.finalizeSpawn`.
    fn finalize_spawn_spider(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut group_data =
            self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data);
        if rand::random_range(0..JOCKEY_ROLL) == 0 {
            self.spawn_skeleton_jockey(level, difficulty, spawn_reason);
        }
        if group_data.is_none() {
            let effect = (difficulty.difficulty() == Difficulty::Hard
                && rand::random::<f32>() < SPECIAL_EFFECT_CHANCE * difficulty.special_multiplier())
            .then(|| spider_effect(rand::random_range(0..SPECIAL_EFFECT_ROLL)));
            group_data = Some(SpawnGroupData::SpiderEffects(SpiderEffectsGroupData {
                effect,
            }));
        }
        if let Some(SpawnGroupData::SpiderEffects(SpiderEffectsGroupData {
            effect: Some(effect),
        })) = group_data
        {
            let _ = self.add_mob_effect(MobEffectInstance::new(effect, 0));
        }
        group_data
    }
}

spider_entity! {
    SpiderEntity, NARROW_VEHICLE_ATTACHMENT_Y;
    entity {}
    living {}
    mob {
        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            self.finalize_spawn_spider(level, difficulty, spawn_reason, group_data)
        }
    }
}
