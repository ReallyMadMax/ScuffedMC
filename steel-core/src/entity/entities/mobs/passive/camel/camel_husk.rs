//! Vanilla `CamelHusk`: the undead camel husks ride out of the desert at night. A camel
//! that despawns, eats rabbit feet, never breeds or grows up, and a mob rider steers.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_data::{CamelEntityData, CamelHuskEntityData};
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events};
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{DowncastType, DowncastTypeKey};

use super::{BRAIN_PROVIDER_HUSK, Camel, CamelSounds, camel_entity, new_camel_mob_base};
use crate::behavior::InteractionResult;
use crate::entity::{
    AbstractHorseBase, AgeableMob, AgeableMobBase, Animal, AnimalBase, Entity as _, EntityBase,
    EntityBaseLoad, LivingEntityBase, Mob, MobBase, SharedEntity, SpawnRule,
    is_dark_enough_to_spawn,
};
use crate::player::Player;
use crate::world::World;

/// Vanilla `CamelHusk.chargeSpeedModifier`: spear charges from its back run this much
/// faster.
const CHARGE_SPEED_MODIFIER: f32 = 4.0;
/// Vanilla `CamelHusk.playStepSound`: its steps are this loud.
const STEP_VOLUME: f32 = 0.4;

/// The camel husk's sounds.
static CAMEL_HUSK_SOUNDS: CamelSounds = CamelSounds {
    ambient: &sound_events::ENTITY_CAMEL_HUSK_AMBIENT,
    hurt: &sound_events::ENTITY_CAMEL_HUSK_HURT,
    death: &sound_events::ENTITY_CAMEL_HUSK_DEATH,
    step: &sound_events::ENTITY_CAMEL_HUSK_STEP,
    step_sand: &sound_events::ENTITY_CAMEL_HUSK_STEP_SAND,
    step_volume: STEP_VOLUME,
    dash: &sound_events::ENTITY_CAMEL_HUSK_DASH,
    dash_ready: &sound_events::ENTITY_CAMEL_HUSK_DASH_READY,
    eat: &sound_events::ENTITY_CAMEL_HUSK_EAT,
    stand: &sound_events::ENTITY_CAMEL_HUSK_STAND,
    sit: &sound_events::ENTITY_CAMEL_HUSK_SIT,
    saddle: &sound_events::ENTITY_CAMEL_HUSK_SADDLE,
};

/// A camel husk.
#[entity_behavior(class = "CamelHusk", spawn_rule)]
pub struct CamelHuskEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    /// Vanilla `dashCooldown`.
    dash_cooldown: SyncMutex<i32>,
    entity_data: SyncMutex<CamelHuskEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `CamelHuskEntity`.
unsafe impl DowncastType for CamelHuskEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/camel_husk");
}

impl CamelHuskEntity {
    /// Vanilla `Monster.checkSurfaceMonstersSpawnRules`, which vanilla registers for
    /// camel husks although they are not monsters.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        (spawn_reason.ignores_light_requirements() || is_dark_enough_to_spawn(level, pos, random))
            && <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
            && (spawn_reason.is_spawner() || level.can_see_sky(pos))
    };

    /// Creates a new camel husk.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a camel husk from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let horse_base = AbstractHorseBase::new();
        let living_base = horse_base.new_living_base(entity_type);
        let mut entity_data = CamelHuskEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let camel_husk = Self {
            base,
            entity_type,
            living_base,
            mob_base: new_camel_mob_base(),
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            dash_cooldown: SyncMutex::new(0),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER_HUSK.make_brain(camel_husk.living_base.brain());
        camel_husk
    }
}

impl Camel for CamelHuskEntity {
    fn dash_cooldown(&self) -> &SyncMutex<i32> {
        &self.dash_cooldown
    }

    fn with_camel_data<R>(&self, f: impl FnOnce(&mut CamelEntityData) -> R) -> R {
        f(self.entity_data.lock().camel_mut())
    }

    fn camel_sounds(&self) -> &'static CamelSounds {
        &CAMEL_HUSK_SOUNDS
    }

    /// Vanilla `CamelHusk.isFood`: rabbit feet.
    fn camel_is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::CAMEL_HUSK_FOOD)
    }

    /// Vanilla `CamelHusk.canMate`.
    fn camel_can_mate(&self, _partner: &dyn Animal) -> bool {
        false
    }

    /// Vanilla `CamelHusk.getBreedOffspring`.
    fn camel_breed_offspring(
        &self,
        _world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        None
    }
}

camel_entity! {
    CamelHuskEntity;
    horse {
        /// Vanilla `CamelHusk.isMobControlled`: a mob riding first steers it.
        fn is_mob_controlled(&self) -> bool {
            self.first_passenger()
                .is_some_and(|passenger| passenger.is_mob())
        }

        /// Vanilla `CamelHusk.canFallInLove`.
        fn horse_can_fall_in_love(&self) -> bool {
            false
        }

        /// Vanilla `CamelHusk.removeWhenFarAway`.
        fn horse_remove_when_far_away(&self, _dist_sqr: f64) -> bool {
            true
        }

        /// Vanilla `CamelHusk.canBeLeashed`: not while a mob steers it.
        fn horse_can_be_leashed(&self) -> bool {
            !self.is_mob_controlled()
        }
    }
    entity {
        /// Vanilla `CamelHusk.interact`: any player interaction keeps it.
        fn interact(
            &self,
            player: &Player,
            hand: InteractionHand,
            location: DVec3,
        ) -> InteractionResult {
            self.set_persistence_required();
            Mob::interact_mob(self, player, hand, location)
        }
    }
    ageable {
        /// Vanilla `CamelHusk.canBeABaby`.
        fn can_be_a_baby(&self) -> bool {
            false
        }
    }
    mob {
        fn charge_speed_modifier(&self) -> f32 {
            CHARGE_SPEED_MODIFIER
        }
    }
}
