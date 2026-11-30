use std::iter::empty;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::SilverfishEntityData;
use steel_registry::{sound_events, vanilla_attributes};
use steel_utils::locks::SyncMutex;
use steel_utils::random::RandomSource;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use crate::behavior::blocks::InfestedBlock;
use crate::entity::ai::goal::{
    ClimbOnTopOfPowderSnowGoal, FloatGoal, HurtByTargetGoal, LOOK_FOR_FRIENDS_DELAY,
    MeleeAttackGoal, NearestAttackableTargetGoal, SilverfishMergeWithStoneGoal,
    SilverfishWakeUpFriendsGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityMovementEmission, EntityPose,
    EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster,
    PathfinderMob, SharedEntity, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, ServerLevelAccessor, World};

const DEFAULT_STEP_HEIGHT: f32 = 0.6;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// Walk-target score of a position standing on a block silverfish can infest.
const HOST_BLOCK_WALK_TARGET_VALUE: f32 = 10.0;
/// Radius around a non-spawner spawn in which a non-creative player blocks it.
const SPAWN_BLOCKING_PLAYER_RANGE: f64 = 5.0;

/// A hostile silverfish entity.
#[entity_behavior(class = "Silverfish", spawn_rule)]
pub struct SilverfishEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<SilverfishEntityData>,
    /// Vanilla `SilverfishWakeUpFriendsGoal.lookForFriends`; see
    /// [`SilverfishWakeUpFriendsGoal`] for why it lives on the entity.
    look_for_friends: SyncMutex<i32>,
}

// SAFETY: The owner-scoped type key uniquely identifies SilverfishEntity.
unsafe impl DowncastType for SilverfishEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/silverfish");
}

impl SilverfishEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_silverfish_spawn_rules;

    /// Outside spawners, also requires no player outside creative and spectator mode
    /// within [`SPAWN_BLOCKING_PLAYER_RANGE`] of the spawn position.
    pub(crate) fn check_silverfish_spawn_rules(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        if !<Self as Monster>::check_any_light_monster_spawn_rules(
            entity_type,
            level,
            spawn_reason,
            pos,
            random,
        ) {
            return false;
        }

        spawn_reason.is_spawner()
            || level
                .get_nearest_player(pos.get_center(), SPAWN_BLOCKING_PLAYER_RANGE, true)
                .is_none()
    }

    /// Creates a new silverfish entity instance.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved silverfish entity.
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
        let mut entity_data = SilverfishEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(1, FloatGoal::new(&mob_base));
            goal_selector.add_goal(1, ClimbOnTopOfPowderSnowGoal::new());
            goal_selector.add_goal(3, SilverfishWakeUpFriendsGoal::new());
            goal_selector.add_goal(4, MeleeAttackGoal::new(1.0, false));
            goal_selector.add_goal(5, SilverfishMergeWithStoneGoal::new());
        }

        {
            let mut target_selector = mob_base.target_selector().lock();
            target_selector.add_goal(1, HurtByTargetGoal::new().set_alert_others(empty()));
            target_selector.add_goal(
                2,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
        }

        let silverfish = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            look_for_friends: SyncMutex::new(0),
        };
        silverfish.set_xp_reward(silverfish.default_xp_reward_monster());
        silverfish
    }

    /// Starts the wake-up countdown unless one is already running
    /// (vanilla `SilverfishWakeUpFriendsGoal.notifyHurt`).
    fn notify_hurt(&self) {
        let mut look_for_friends = self.look_for_friends.lock();
        if *look_for_friends == 0 {
            *look_for_friends = LOOK_FOR_FRIENDS_DELAY;
        }
    }

    /// Remaining goal ticks before this silverfish wakes nearby infested blocks.
    #[must_use]
    pub(crate) fn look_for_friends(&self) -> i32 {
        *self.look_for_friends.lock()
    }

    /// Counts the wake-up countdown down by one goal tick and returns what remains.
    pub(crate) fn decrement_look_for_friends(&self) -> i32 {
        let mut look_for_friends = self.look_for_friends.lock();
        *look_for_friends -= 1;
        *look_for_friends
    }
}

impl DefaultEntityPush for SilverfishEntity {}

impl Entity for SilverfishEntity {
    fn is_hard_collision_relevant(&self) -> bool {
        false
    }

    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::Events
    }

    fn tick(self: Arc<Self>) {
        // Vanilla snaps the body yaw to the entity yaw before every tick.
        self.living_base.set_y_body_rot(self.rotation().0);
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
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

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_SILVERFISH_STEP,
            STEP_SOUND_VOLUME,
            STEP_SOUND_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
    }
}

impl LivingEntity for SilverfishEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        let clamped = health.clamp(0.0, max_health);
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    fn set_y_body_rot(&self, y_body_rot: f32) {
        let (_, pitch) = self.rotation();
        self.set_rotation((y_body_rot, pitch));
        self.living_base.set_y_body_rot(y_body_rot);
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source) {
            return false;
        }

        if source.causing_entity().is_some()
            || source.is(&DamageTypeTag::ALWAYS_TRIGGERS_SILVERFISH)
        {
            self.notify_hurt();
        }

        self.default_hurt_server(world, source, amount)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SILVERFISH_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SILVERFISH_DEATH)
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
}

impl Mob for SilverfishEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SILVERFISH_AMBIENT)
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }
}

impl Monster for SilverfishEntity {}

impl PathfinderMob for SilverfishEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if InfestedBlock::is_compatible_host_block(level.get_block_state(pos.below())) {
            return HOST_BLOCK_WALK_TARGET_VALUE;
        }
        self.get_walk_target_value_monster(pos, level)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_damage_types, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::SilverfishEntity;
    use crate::entity::ai::goal::LOOK_FOR_FRIENDS_DELAY;
    use crate::entity::damage::DamageSource;
    use crate::entity::{LivingEntity, SharedEntity, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn only_attributed_or_magic_damage_alerts_friends() {
        init_vanilla_registry();
        let fixture = fresh_test_world("silverfish_hurt_alerts_friends");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let spawn = |x| {
            let silverfish = Arc::new(SilverfishEntity::new(
                &vanilla_entities::SILVERFISH,
                next_entity_id(),
                DVec3::new(x, 65.0, 8.5),
                Arc::downgrade(world),
            ));
            world
                .try_add_entity(Arc::<SilverfishEntity>::clone(&silverfish))
                .expect("silverfish should attach to the loaded chunk");
            silverfish
        };

        let unattributed = spawn(2.5);
        unattributed.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            1.0,
        );
        assert_eq!(unattributed.look_for_friends(), 0);

        let magic = spawn(5.5);
        magic.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::MAGIC),
            1.0,
        );
        assert_eq!(magic.look_for_friends(), LOOK_FOR_FRIENDS_DELAY);

        let victim = spawn(8.5);
        let mob: SharedEntity = spawn(11.5);
        victim.hurt_server(
            world,
            &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, mob),
            1.0,
        );
        assert_eq!(victim.look_for_friends(), LOOK_FOR_FRIENDS_DELAY);
        victim.decrement_look_for_friends();
        victim.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::MAGIC),
            1.0,
        );
        assert_eq!(
            victim.look_for_friends(),
            LOOK_FOR_FRIENDS_DELAY - 1,
            "a running countdown is not restarted"
        );
    }
}
