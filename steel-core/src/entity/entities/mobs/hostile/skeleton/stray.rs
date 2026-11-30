//! Vanilla `Stray`: the frozen skeleton of snowy biomes. Its arrows slow what they hit.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::StrayEntityData;
use steel_registry::{sound_events, vanilla_blocks, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::random::RandomSource;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::entity::damage::DamageSource;
use crate::entity::skeleton::{abstract_skeleton_entity, add_arrow_effect};
use crate::entity::{
    EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntityBase, Mob as _, MobBase, Monster,
    SharedEntity, SkeletonBase, SpawnRule, get_mob_arrow,
};
use crate::world::{ServerLevelAccessor, World};

/// Vanilla `new MobEffectInstance(MobEffects.SLOWNESS, 600)`.
const ARROW_SLOWNESS_TICKS: i32 = 600;

/// Vanilla `Stray`.
#[entity_behavior(class = "Stray", spawn_rule)]
pub struct StrayEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    skeleton_base: SkeletonBase,
    entity_data: SyncMutex<StrayEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies StrayEntity.
unsafe impl DowncastType for StrayEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/stray");
}

impl StrayEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_stray_spawn_rules;

    /// Creates a new stray.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved stray.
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
        let mut entity_data = StrayEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        SkeletonBase::register_goals(&mob_base);
        let skeleton_base = SkeletonBase::new(&mob_base);
        let stray = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            skeleton_base,
            entity_data: SyncMutex::new(entity_data),
        };
        stray.set_xp_reward(stray.default_xp_reward_monster());
        stray
    }

    /// The sky part of vanilla `Stray.checkStraySpawnRules`: the sky check made from the
    /// top of any powder snow piled above `pos`. Powder snow dims sky light by one, so the
    /// top block of such a pile never sees the sky either; this mirrors vanilla as is.
    #[must_use]
    pub fn sees_sky_through_powder_snow(level: &dyn ServerLevelAccessor, pos: BlockPos) -> bool {
        let mut check_sky_pos = pos.above();
        while level.get_block_state(check_sky_pos).get_block() == &vanilla_blocks::POWDER_SNOW {
            check_sky_pos = check_sky_pos.above();
        }
        level.can_see_sky(check_sky_pos.below())
    }

    /// Vanilla `Stray.checkStraySpawnRules`: a monster spawn under open sky, which powder
    /// snow does not hide.
    fn check_stray_spawn_rules(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        <Self as Monster>::check_monster_spawn_rules(entity_type, level, spawn_reason, pos, random)
            && (spawn_reason.is_spawner() || Self::sees_sky_through_powder_snow(level, pos))
    }
}

abstract_skeleton_entity! {
    StrayEntity;
    entity {}
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_STRAY_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_STRAY_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_STRAY_AMBIENT)
        }
    }
    skeleton {
        fn skeleton_step_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_STRAY_STEP
        }

        fn skeleton_get_arrow(
            &self,
            world: &Arc<World>,
            entity: &SharedEntity,
            projectile: &ItemStack,
            power: f32,
            fired_from_weapon: &ItemStack,
        ) -> SharedEntity {
            let arrow = get_mob_arrow(world, entity, projectile, power, Some(fired_from_weapon));
            add_arrow_effect(&arrow, vanilla_mob_effects::SLOWNESS, ARROW_SLOWNESS_TICKS);
            arrow
        }
    }
}
