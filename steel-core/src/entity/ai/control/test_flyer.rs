//! A minimal flying mob for move-control tests.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::locks::SyncMutex;

use crate::entity::{Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase};
use crate::world::World;

/// A mob with the happy ghast's attributes, including its flying speed.
pub(super) struct TestFlyer {
    base: EntityBase,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

impl TestFlyer {
    pub(super) fn new(position: DVec3, world: Weak<World>) -> Arc<Self> {
        init_vanilla_registry();
        Arc::new(Self {
            base: EntityBase::new(1, position, vanilla_entities::HAPPY_GHAST.dimensions, world),
            living_base: LivingEntityBase::new(&vanilla_entities::HAPPY_GHAST),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        })
    }
}

crate::entity::impl_test_downcast_type!(TestFlyer);

impl Entity for TestFlyer {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        &vanilla_entities::HAPPY_GHAST
    }
}

impl LivingEntity for TestFlyer {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.health.lock()
    }

    fn set_health(&self, health: f32) {
        *self.health.lock() = health;
    }
}

impl Mob for TestFlyer {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.mob_flags.lock()
    }

    fn set_mob_flags(&self, flags: i8) {
        *self.mob_flags.lock() = flags;
    }
}
