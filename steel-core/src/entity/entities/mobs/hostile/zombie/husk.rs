//! Vanilla `Husk`: the desert zombie. It does not burn in daylight, spawns only under
//! open sky, makes its victims hungry and turns into a zombie under water.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityAttachments, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::HuskEntityData;
use steel_registry::{
    level_events, sound_events, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use super::{goals, zombie_dimensions};
use crate::entity::EntityPose;
use crate::entity::damage::DamageSource;
use crate::entity::zombie::{
    BABY_HEIGHT, BABY_VEHICLE_ATTACHMENTS, BABY_WIDTH, PICK_UP_LOOT_CHANCE, ZombieBase,
    zombie_entity,
};
use crate::entity::{
    ENTITIES, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntityBase, Mob,
    MobBase, MobEffectInstance, Monster, SharedEntity, SpawnGroupData, SpawnRule, Zombie,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
const BABY_EYE_HEIGHT: f32 = 0.825;
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);
/// An empty-handed hit causes this many ticks of hunger per effective difficulty level.
const HUNGER_TICKS_PER_DIFFICULTY: i32 = 140;
/// Vanilla `Husk.finalizeSpawn`: a natural husk with room for one rides a camel husk this
/// often.
const CAMEL_HUSK_JOCKEY_CHANCE: f32 = 0.1;
/// Vanilla `Husk.finalizeSpawn`: the camel husk's room is checked from the block centre.
const BLOCK_CENTER_OFFSET: f64 = 0.5;

/// Vanilla `Husk`.
#[entity_behavior(class = "Husk", spawn_rule)]
pub struct HuskEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    zombie_base: ZombieBase,
    entity_data: SyncMutex<HuskEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies HuskEntity.
unsafe impl DowncastType for HuskEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/husk");
}

impl HuskEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_surface_monsters_spawn_rules;

    /// Creates a new husk.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved husk.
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
        let mut entity_data = HuskEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        ZombieBase::register_goals(&mob_base, goals::TURTLE_EGG_SOUNDS);
        ZombieBase::add_behaviour_goals(&mob_base);

        let husk = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            zombie_base: ZombieBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        husk.set_xp_reward(husk.default_xp_reward_monster());
        husk
    }

    /// Vanilla `Husk.doHurtTarget`: an empty-handed hit also makes the target hungry.
    fn do_hurt_target_husk(
        &self,
        entity: &SharedEntity,
        world: &World,
        target: &SharedEntity,
    ) -> bool {
        if !self.do_hurt_target_zombie(entity, world, target) {
            return false;
        }
        let Some(living_target) = target.as_living_entity() else {
            return true;
        };
        if !self.equipment_in_slot(EquipmentSlot::MainHand).is_empty() {
            return true;
        }
        let difficulty = world
            .get_current_difficulty_at(self.block_position())
            .effective_difficulty();
        let _ = living_target.add_mob_effect_with_source(
            MobEffectInstance::with_duration(
                vanilla_mob_effects::HUNGER,
                HUNGER_TICKS_PER_DIFFICULTY * difficulty as i32,
                0,
            ),
            Some(self),
        );
        true
    }

    /// Vanilla `Husk.finalizeSpawn`: the zombie spawn, then another loot-pickup roll.
    fn finalize_spawn_husk(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = self.finalize_spawn_zombie(level, difficulty, spawn_reason, group_data);
        if spawn_reason != EntitySpawnReason::Conversion {
            self.set_can_pick_up_loot(
                rand::random::<f32>() < PICK_UP_LOOT_CHANCE * difficulty.special_multiplier(),
            );
        }
        // Vanilla wraps the zombie group data in a fresh `HuskGroupData` on every call,
        // so its `triedToSpawnCamelHusk` never outlives this spawn.
        if matches!(group_data, Some(SpawnGroupData::Zombie(_)))
            && spawn_reason == EntitySpawnReason::Natural
        {
            self.try_ride_camel_husk(level, difficulty, spawn_reason);
        }
        group_data
    }

    /// The camel-husk part of vanilla `Husk.finalizeSpawn`: with room for one, a tenth of
    /// natural husks take an iron spear and ride a new camel husk that carries a parched
    /// too. The husk is not in a world yet, so it queues the camel husk to board when it
    /// is added.
    fn try_ride_camel_husk(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
    ) {
        let pos = self.block_position();
        let room = vanilla_entities::CAMEL_HUSK.spawn_aabb(
            f64::from(pos.x()) + BLOCK_CENTER_OFFSET,
            f64::from(pos.y()),
            f64::from(pos.z()) + BLOCK_CENTER_OFFSET,
        );
        if !level.no_collision(room) || rand::random::<f32>() >= CAMEL_HUSK_JOCKEY_CHANCE {
            return;
        }
        self.living_base.equipment().lock().set(
            EquipmentSlot::MainHand,
            ItemStack::new(&vanilla_items::IRON_SPEAR),
        );
        let world = level.get_level();
        let Some(camel_husk) = ENTITIES.create(
            &vanilla_entities::CAMEL_HUSK,
            self.position(),
            Arc::downgrade(&world),
        ) else {
            return;
        };
        if let Some(mob) = camel_husk.as_mob() {
            let _ = mob.finalize_spawn(level, difficulty, spawn_reason, None);
        }
        if let Some(parched) = ENTITIES.create(
            &vanilla_entities::PARCHED,
            self.position(),
            Arc::downgrade(&world),
        ) {
            parched.set_rotation((self.rotation().0, 0.0));
            if let Some(mob) = parched.as_mob() {
                let _ = mob.finalize_spawn(level, difficulty, spawn_reason, None);
            }
            camel_husk.base().queue_spawn_passenger(parched);
        }
        self.base().queue_spawn_vehicle(camel_husk, true);
    }
}

zombie_entity! {
    HuskEntity;
    entity {
        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            zombie_dimensions(self, BABY_DIMENSIONS)
        }

        fn play_step_sound(&self, _pos: BlockPos, _state: BlockStateId) {
            self.play_sound(&sound_events::ENTITY_HUSK_STEP, STEP_SOUND_VOLUME, STEP_SOUND_PITCH);
        }
    }
    living {
        fn hurt_sound(
            &self,
            _source: &DamageSource,
        ) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_HUSK_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_HUSK_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_HUSK_AMBIENT)
        }

        fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
            self.do_hurt_target_husk(entity, world, target)
        }

        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            self.finalize_spawn_husk(level, difficulty, spawn_reason, group_data)
        }
    }
    zombie {
        fn converts_to_when_drowning(&self) -> EntityTypeRef {
            &vanilla_entities::ZOMBIE
        }

        fn zombie_conversion_sound(&self) -> i32 {
            level_events::SOUND_HUSK_TO_ZOMBIE
        }
    }
}
