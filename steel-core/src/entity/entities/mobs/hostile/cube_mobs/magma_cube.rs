//! Vanilla `MagmaCube`: the fire-immune cube of the nether, which hops high, swims up
//! lava and hurts even at its smallest.
//!
//! VANILLA CLIENT-LOCAL: the `FLAME` landing particles and the slower squish decay.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::MagmaCubeEntityData;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{sound_events, vanilla_attributes};
use steel_utils::locks::SyncMutex;
use steel_utils::random::RandomSource;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, Identifier};

use super::register_enemy_goals;
use crate::entity::ai::control::CubeMobMoveControl;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractCubeMob, AgeableMob, AgeableMobBase, AgeableMobGroupData, CubeMobBase, Enemy, Entity,
    EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, RemovalReason, SharedEntity, SpawnGroupData,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `setSize`: armor per size.
const ARMOR_PER_SIZE: i32 = 3;
/// Vanilla `getJumpDelay`: magma cubes wait this many times longer between hops.
const JUMP_DELAY_MULTIPLIER: i32 = 4;
/// Vanilla `jumpFromGround`: extra jump power per size.
const JUMP_BOOST_PER_SIZE: f32 = 0.1;
/// Vanilla `jumpInLiquid`: the upward speed of a lava jump, plus some per size.
const LAVA_JUMP_SPEED: f32 = 0.22;
const LAVA_JUMP_SPEED_PER_SIZE: f32 = 0.05;
/// Vanilla `getAttackDamage`: bonus damage over the attribute.
const ATTACK_DAMAGE_BONUS: f32 = 2.0;
/// Vanilla `getLightLevelDependentMagicValue`: magma cubes always count as fully lit.
const LIGHT_LEVEL_DEPENDENT_MAGIC_VALUE: f32 = 1.0;

/// A magma cube.
#[entity_behavior(class = "MagmaCube", spawn_rule)]
pub struct MagmaCubeEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    cube_mob_base: CubeMobBase,
    entity_data: SyncMutex<MagmaCubeEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies MagmaCubeEntity.
unsafe impl DowncastType for MagmaCubeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/magma_cube");
}

impl MagmaCubeEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_magma_cube_spawn_rules;

    /// Magma cubes spawn anywhere outside peaceful, without even a surface check.
    pub(crate) fn check_magma_cube_spawn_rules(
        _entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        _spawn_reason: EntitySpawnReason,
        _pos: BlockPos,
        _random: &mut RandomSource,
    ) -> bool {
        level.difficulty() != Difficulty::Peaceful
    }

    /// Creates a magma cube.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved magma cube.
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
        let mut entity_data = MagmaCubeEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        CubeMobBase::register_goals(&mob_base);
        register_enemy_goals(&mob_base);

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            cube_mob_base: CubeMobBase::new(),
            entity_data: SyncMutex::new(entity_data),
        }
    }
}

impl Enemy for MagmaCubeEntity {}

impl Entity for MagmaCubeEntity {
    fn is_hard_collision_relevant(&self) -> bool {
        false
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
        self.tick_cube_mob();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.dimensions_cube_mob()
    }

    fn refresh_dimensions(&self) {
        self.refresh_dimensions_cube_mob();
    }

    fn passenger_attachment_point(&self, _passenger: &dyn Entity) -> DVec3 {
        self.passenger_attachment_point_cube_mob()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Hostile
    }

    /// Magma cubes never look burning.
    fn is_on_fire(&self) -> bool {
        false
    }

    fn get_light_level_dependent_magic_value(&self) -> f32 {
        LIGHT_LEVEL_DEPENDENT_MAGIC_VALUE
    }

    fn push_entity(&self, entity: &dyn Entity) {
        self.push_entity_cube_mob(entity);
    }

    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        if self.can_deal_damage() {
            let attacker: SharedEntity = Arc::<Self>::clone(&self);
            let target: SharedEntity = Arc::<Player>::clone(player);
            self.deal_damage(&attacker, &target);
        }
    }

    /// Vanilla splits in `remove`, which only killing and discarding go through.
    fn set_removed(&self, reason: RemovalReason) {
        if reason.should_destroy() {
            self.split_cube_mob();
        }
        self.default_set_removed(reason);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_cube_mob(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_cube_mob(nbt);
    }
}

impl LivingEntity for MagmaCubeEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn sound_volume(&self) -> f32 {
        self.sound_volume_cube_mob()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.is_tiny() {
            &sound_events::ENTITY_MAGMA_CUBE_HURT_SMALL
        } else {
            &sound_events::ENTITY_MAGMA_CUBE_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_tiny() {
            &sound_events::ENTITY_MAGMA_CUBE_DEATH_SMALL
        } else {
            &sound_events::ENTITY_MAGMA_CUBE_DEATH
        })
    }

    /// Larger magma cubes jump higher.
    fn jump_from_ground(&self) {
        self.jump_from_ground_cube_mob(
            self.get_jump_power() + self.size() as f32 * JUMP_BOOST_PER_SIZE,
        );
    }

    /// Magma cubes shoot up through lava, faster the larger they are.
    fn jump_in_liquid(&self, fluid_tag: &Identifier) {
        if *fluid_tag != FluidTag::LAVA {
            self.default_jump_in_liquid(fluid_tag);
            return;
        }
        let movement = self.velocity();
        let speed = LAVA_JUMP_SPEED + self.size() as f32 * LAVA_JUMP_SPEED_PER_SIZE;
        self.set_velocity(DVec3::new(movement.x, f64::from(speed), movement.z));
        self.mark_velocity_sync();
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        result
    }
}

impl Mob for MagmaCubeEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn tick_move_control(&self) {
        CubeMobMoveControl::tick(self);
    }

    fn max_head_x_rot(&self) -> f32 {
        0.0
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = group_data.or(Some(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_should_spawn_baby(false),
        )));
        self.finalize_spawn_cube_mob(level, difficulty, spawn_reason, group_data)
    }
}

impl AgeableMob for MagmaCubeEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }

    fn can_be_a_baby(&self) -> bool {
        false
    }

    /// Cube mobs never breed.
    fn get_breed_offspring(
        &self,
        _world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        None
    }
}

impl PathfinderMob for MagmaCubeEntity {}

impl AbstractCubeMob for MagmaCubeEntity {
    fn cube_mob_base(&self) -> &CubeMobBase {
        &self.cube_mob_base
    }

    fn size(&self) -> i32 {
        *self.entity_data.lock().abstract_cube_mob().id_size.get()
    }

    fn set_synced_size(&self, size: i32) {
        self.entity_data
            .lock()
            .abstract_cube_mob_mut()
            .id_size
            .set(size);
    }

    fn jump_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_MAGMA_CUBE_JUMP
    }

    fn squish_sound(&self) -> SoundEventRef {
        if self.is_tiny() {
            &sound_events::ENTITY_MAGMA_CUBE_SQUISH_SMALL
        } else {
            &sound_events::ENTITY_MAGMA_CUBE_SQUISH
        }
    }

    /// Magma cubes also hit for their size, drop as much experience and wear armor.
    ///
    /// Vanilla scales the armor by the requested size, before clamping.
    fn set_size(&self, size: i32, update_health: bool) {
        self.default_set_size(size, update_health);
        let actual_size = self.size();
        {
            let mut attributes = self.attributes().lock();
            attributes.set_base_value(vanilla_attributes::ATTACK_DAMAGE, f64::from(actual_size));
            attributes.set_base_value(
                vanilla_attributes::ARMOR,
                f64::from(size.wrapping_mul(ARMOR_PER_SIZE)),
            );
        }
        self.set_xp_reward(actual_size);
    }

    fn jump_delay(&self) -> i32 {
        self.default_jump_delay() * JUMP_DELAY_MULTIPLIER
    }

    /// Even the smallest magma cubes hurt.
    fn can_deal_damage(&self) -> bool {
        self.is_effective_ai()
    }

    fn attack_damage(&self) -> f32 {
        self.default_attack_damage() + ATTACK_DAMAGE_BONUS
    }
}
