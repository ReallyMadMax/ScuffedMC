//! Vanilla `Giant`: the giant zombie of commands and spawn eggs. A huge monster with no
//! goals of its own that likes dark ground.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::GiantEntityData;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, Monster, PathfinderMob, SharedEntity, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, World};

/// A giant.
#[entity_behavior(class = "Giant", spawn_rule)]
pub struct GiantEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<GiantEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies GiantEntity.
unsafe impl DowncastType for GiantEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/giant");
}

impl GiantEntity {
    /// Vanilla `SpawnPlacements`: `Monster.checkMonsterSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a giant.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved giant.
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
        let mut entity_data = GiantEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let giant = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
        };
        giant
            .mob_base
            .set_xp_reward(giant.default_xp_reward_monster());
        giant
    }
}

impl DefaultEntityPush for GiantEntity {}

impl Entity for GiantEntity {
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

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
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

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
    }
}

impl LivingEntity for GiantEntity {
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

    fn hurt_sound(&self, source: &DamageSource) -> Option<SoundEventRef> {
        Monster::hurt_sound_monster(self, source)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Monster::death_sound_monster(self)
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

impl Mob for GiantEntity {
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
}

impl Monster for GiantEntity {}

impl PathfinderMob for GiantEntity {
    /// Vanilla `Giant.getWalkTargetValue`: the light cost itself, not `Monster`'s
    /// negation.
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        level.pathfinding_cost_from_light_levels(pos)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_entities};
    use steel_utils::{BlockPos, ChunkPos, Downcast as _};

    use super::GiantEntity;
    use crate::entity::{ENTITIES, LivingEntity as _, Mob as _, PathfinderMob as _, init_entities};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
    use crate::world::LevelReader as _;

    #[test]
    fn giants_spawn_huge_and_strong_with_no_goals() {
        init_vanilla_registry();
        init_entities();
        let world_fixture = fresh_test_world("giant_spawn");
        let world = &world_fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));

        let giant = ENTITIES
            .create(
                &vanilla_entities::GIANT,
                DVec3::new(8.0, 65.0, 8.0),
                Arc::downgrade(world),
            )
            .expect("giants have a factory");
        let giant = giant.downcast_ref::<GiantEntity>().expect("a giant");

        assert_eq!(giant.get_max_health(), 100.0);
        let attributes = giant.attributes().lock();
        assert_eq!(
            attributes.required_value(vanilla_attributes::ATTACK_DAMAGE),
            50.0
        );
        assert_eq!(
            attributes.required_value(vanilla_attributes::MOVEMENT_SPEED),
            0.5
        );
        drop(attributes);
        assert!(
            giant
                .mob_base()
                .goal_selector()
                .lock()
                .available_goal_priorities()
                .is_empty(),
            "vanilla `Giant` registers no goals"
        );
    }

    #[test]
    fn giants_favour_dark_ground_unlike_other_monsters() {
        init_vanilla_registry();
        let world_fixture = fresh_test_world("giant_walk_target");
        let world = &world_fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let giant = GiantEntity::new(
            &vanilla_entities::GIANT,
            1,
            DVec3::new(8.0, 65.0, 8.0),
            Arc::downgrade(world),
        );
        let pos = BlockPos::new(8, 65, 8);
        let cost = world.as_ref().pathfinding_cost_from_light_levels(pos);
        assert_ne!(cost, 0.0, "the test spot has a light cost");

        assert_eq!(
            giant.get_walk_target_value_in(pos, world.as_ref()),
            cost,
            "vanilla `Giant.getWalkTargetValue` drops `Monster`'s minus sign"
        );
    }
}
