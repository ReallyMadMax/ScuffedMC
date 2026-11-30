//! Vanilla `Slime`: the green cube of swamps and slime chunks.
//!
//! VANILLA CLIENT-LOCAL: the `ITEM_SLIME` landing particles.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_entity_data::SlimeEntityData;
use steel_registry::{sound_events, vanilla_attributes};
use steel_utils::locks::SyncMutex;
use steel_utils::random::worldgen_random::WorldgenRandom;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, ChunkPos, DowncastType, DowncastTypeKey};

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

/// Vanilla `checkSlimeSpawnRules`: surface slimes spawn strictly between these heights.
const SURFACE_SPAWN_MIN_Y: i32 = 50;
const SURFACE_SPAWN_MAX_Y: i32 = 70;
/// Surface slimes need at most a light level rolled below this.
const SURFACE_SPAWN_LIGHT_ROLL_BOUND: i32 = 8;
/// Vanilla `checkSlimeSpawnRules`'s salt for [`WorldgenRandom::seed_slime_chunk`].
const SLIME_CHUNK_SALT: i64 = 987_234_911;
/// One chunk in this many is a slime chunk, and a slime chunk spawn goes ahead one time in
/// this many.
const SLIME_CHUNK_ODDS: i32 = 10;
/// Slime chunk spawns happen strictly below this height.
const SLIME_CHUNK_SPAWN_MAX_Y: i32 = 40;

/// A slime.
#[entity_behavior(class = "Slime", spawn_rule)]
pub struct SlimeEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    cube_mob_base: CubeMobBase,
    entity_data: SyncMutex<SlimeEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SlimeEntity.
unsafe impl DowncastType for SlimeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/slime");
}

impl SlimeEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_slime_spawn_rules;

    /// Slimes spawn from spawners on any valid surface, on the surface of slimy biomes in
    /// the dark by moonlight, and deep in slime chunks.
    pub(crate) fn check_slime_spawn_rules(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        if level.difficulty() == Difficulty::Peaceful {
            return false;
        }
        if spawn_reason.is_spawner() {
            return <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos);
        }

        let world = level.get_level();
        if level
            .biome_at(pos)
            .is_some_and(|biome| biome.has_tag(&BiomeTag::ALLOWS_SURFACE_SLIME_SPAWNS))
            && pos.y() > SURFACE_SPAWN_MIN_Y
            && pos.y() < SURFACE_SPAWN_MAX_Y
            && random.next_f32() < world.surface_slime_spawn_chance()
            && i32::from(level.max_local_raw_brightness(pos, level.sky_darkening()))
                <= random.next_i32_bounded(SURFACE_SPAWN_LIGHT_ROLL_BOUND)
        {
            return <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos);
        }

        // Vanilla gives up unless the level is a `WorldGenLevel`; every spawn level, the
        // live world or a worldgen region, is one and has the world seed.
        let slime_chunk = Self::is_slime_chunk(ChunkPos::from_block_pos(pos), world.seed());
        if random.next_i32_bounded(SLIME_CHUNK_ODDS) == 0
            && slime_chunk
            && pos.y() < SLIME_CHUNK_SPAWN_MAX_Y
        {
            return <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos);
        }
        false
    }

    /// Whether slimes spawn deep in `chunk` of a world with `seed`.
    #[must_use]
    pub fn is_slime_chunk(chunk: ChunkPos, seed: i64) -> bool {
        WorldgenRandom::seed_slime_chunk(chunk.0.x, chunk.0.y, seed, SLIME_CHUNK_SALT)
            .next_i32_bounded(SLIME_CHUNK_ODDS)
            == 0
    }

    /// Creates a slime.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved slime.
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
        let mut entity_data = SlimeEntityData::new();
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

impl Enemy for SlimeEntity {}

impl Entity for SlimeEntity {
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

impl LivingEntity for SlimeEntity {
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
            &sound_events::ENTITY_SLIME_HURT_SMALL
        } else {
            &sound_events::ENTITY_SLIME_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_tiny() {
            &sound_events::ENTITY_SLIME_DEATH_SMALL
        } else {
            &sound_events::ENTITY_SLIME_DEATH
        })
    }

    fn jump_from_ground(&self) {
        self.jump_from_ground_cube_mob(self.get_jump_power());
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

impl Mob for SlimeEntity {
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

impl AgeableMob for SlimeEntity {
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

impl PathfinderMob for SlimeEntity {}

impl AbstractCubeMob for SlimeEntity {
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
        if self.is_tiny() {
            &sound_events::ENTITY_SLIME_JUMP_SMALL
        } else {
            &sound_events::ENTITY_SLIME_JUMP
        }
    }

    fn squish_sound(&self) -> SoundEventRef {
        if self.is_tiny() {
            &sound_events::ENTITY_SLIME_SQUISH_SMALL
        } else {
            &sound_events::ENTITY_SLIME_SQUISH
        }
    }

    /// Slimes also hit for their size and drop as much experience.
    fn set_size(&self, size: i32, update_health: bool) {
        self.default_set_size(size, update_health);
        let actual_size = self.size();
        self.attributes()
            .lock()
            .set_base_value(vanilla_attributes::ATTACK_DAMAGE, f64::from(actual_size));
        self.set_xp_reward(actual_size);
    }
}
