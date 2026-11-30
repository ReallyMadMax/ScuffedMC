//! Vanilla `CaveSpider`: the small mineshaft spider. Its bite poisons, and it spawns
//! without the spider's jockey or effects.

use std::sync::Weak;

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entity_data::CaveSpiderEntityData;
use steel_registry::vanilla_mob_effects;
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{DowncastType, DowncastTypeKey};

// The spider glue names the parent's imports.
use super::*;
use super::{register_spider_goals, spider_entity};
use crate::entity::mob::do_hurt_target_default;
use crate::entity::{
    EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntityBase, Mob as _, MobBase,
    MobEffectInstance, Monster, SharedEntity, SpawnGroupData, SpawnRule,
};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// A rider no wider than the cave spider sits this high (times the scale).
const NARROW_VEHICLE_ATTACHMENT_Y: f64 = 0.218_75;
/// Seconds of poison a bite gives on normal and hard.
const NORMAL_POISON_SECONDS: i32 = 7;
const HARD_POISON_SECONDS: i32 = 15;
const TICKS_PER_SECOND: i32 = 20;

/// Vanilla `CaveSpider`.
#[entity_behavior(class = "CaveSpider", spawn_rule)]
pub struct CaveSpiderEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<CaveSpiderEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies CaveSpiderEntity.
unsafe impl DowncastType for CaveSpiderEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/cave_spider");
}

impl CaveSpiderEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new cave spider.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved cave spider.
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
        let mut entity_data = CaveSpiderEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_spider_goals(&mob_base);
        let cave_spider = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
        };
        cave_spider.set_xp_reward(cave_spider.default_xp_reward_monster());
        cave_spider
    }

    /// Vanilla `CaveSpider.doHurtTarget`: a hit poisons, longer on hard.
    fn do_hurt_target_cave_spider(
        &self,
        entity: &SharedEntity,
        world: &World,
        target: &SharedEntity,
    ) -> bool {
        if !do_hurt_target_default(self, entity, world, target) {
            return false;
        }
        let poison_seconds = match world.difficulty() {
            Difficulty::Normal => NORMAL_POISON_SECONDS,
            Difficulty::Hard => HARD_POISON_SECONDS,
            _ => 0,
        };
        if poison_seconds > 0
            && let Some(living) = target.as_living_entity()
        {
            let _ = living.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::POISON,
                    poison_seconds * TICKS_PER_SECOND,
                    0,
                ),
                Some(self),
            );
        }
        true
    }
}

spider_entity! {
    CaveSpiderEntity, NARROW_VEHICLE_ATTACHMENT_Y;
    entity {}
    living {}
    mob {
        fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
            self.do_hurt_target_cave_spider(entity, world, target)
        }

        /// Vanilla `CaveSpider.finalizeSpawn` skips the spider's (and mob's) setup.
        fn finalize_spawn(
            &self,
            _level: &dyn ServerLevelAccessor,
            _difficulty: DifficultyInstance,
            _spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            group_data
        }
    }
}
