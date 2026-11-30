//! Brain core tests on a minimal brain-driven mob.

mod activity;
mod adults;
mod amphibian_behaviors;
mod behavior;
mod doors;
mod hunting;
mod long_jump;
mod look;
mod memory;
mod nbt;
mod sensing;
mod sensors;

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::locks::SyncMutex;

use super::behavior::{BehaviorContext, BehaviorHooks};
use super::{Brain, BrainProvider};
use crate::entity::{
    Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity,
    next_entity_id,
};
use crate::test_support::{TestWorld, advance_test_game_time_to, fresh_test_world};
use crate::world::World;

struct TestBrainMob {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

crate::entity::impl_test_downcast_type!(TestBrainMob);

impl Entity for TestBrainMob {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }
}

impl LivingEntity for TestBrainMob {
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

impl Mob for TestBrainMob {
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

impl PathfinderMob for TestBrainMob {}

/// A test world and one mob whose brain comes from `provider`.
struct BrainFixture {
    fixture: TestWorld,
    mob: Arc<TestBrainMob>,
    entity: SharedEntity,
}

impl BrainFixture {
    fn new(key: &'static str, provider: &'static BrainProvider<TestBrainMob>) -> Self {
        Self::with_type(key, provider, &vanilla_entities::ZOMBIE)
    }

    /// A fixture whose mob has the attributes of `entity_type`.
    fn with_type(
        key: &'static str,
        provider: &'static BrainProvider<TestBrainMob>,
        entity_type: EntityTypeRef,
    ) -> Self {
        init_vanilla_registry();
        let fixture = fresh_test_world(key);
        let mob = Arc::new(TestBrainMob::new(
            entity_type,
            DVec3::new(8.5, 64.0, 8.5),
            Arc::downgrade(&fixture.world),
        ));
        provider.make_brain(mob.living_base().brain());
        let entity: SharedEntity = Arc::<TestBrainMob>::clone(&mob);
        Self {
            fixture,
            mob,
            entity,
        }
    }

    fn world(&self) -> &Arc<World> {
        &self.fixture.world
    }

    fn brain(&self) -> &Brain {
        self.mob.living_base().brain()
    }

    /// The arguments a behavior receives for this fixture's mob at the current time.
    fn ctx(&self) -> BehaviorContext<'_, TestBrainMob> {
        BehaviorContext {
            world: self.world(),
            body: &self.mob,
            entity: &self.entity,
            game_time: self.world().game_time(),
        }
    }

    /// Advances the game clock by one tick without ticking the brain.
    fn advance_time(&self) {
        let world = self.world();
        advance_test_game_time_to(world, world.game_time() + 1);
    }

    /// Advances the game clock one tick and runs one brain tick.
    fn tick(&self) {
        let world = self.world();
        advance_test_game_time_to(world, world.game_time() + 1);
        self.brain().tick(world, &self.entity);
    }
}

impl TestBrainMob {
    fn new(entity_type: EntityTypeRef, position: DVec3, world: Weak<World>) -> Self {
        Self {
            base: EntityBase::new(next_entity_id(), position, entity_type.dimensions, world),
            entity_type,
            living_base: LivingEntityBase::new(entity_type),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        }
    }
}

/// A detached mob for tests that never tick the brain.
fn detached_mob() -> TestBrainMob {
    init_vanilla_registry();
    TestBrainMob::new(&vanilla_entities::ZOMBIE, DVec3::ZERO, Weak::new())
}

thread_local! {
    /// What recording behaviors did, in order, on this test's thread.
    static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn record(event: String) {
    EVENTS.with(|events| events.borrow_mut().push(event));
}

fn take_events() -> Vec<String> {
    EVENTS.with(RefCell::take)
}

/// Logs its lifecycle and keeps running until its time limit.
struct Recording(&'static str);

impl BehaviorHooks<TestBrainMob> for Recording {
    fn start(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) {
        record(format!("start {} @{}", self.0, ctx.game_time));
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) {
        record(format!("tick {} @{}", self.0, ctx.game_time));
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) {
        record(format!("stop {} @{}", self.0, ctx.game_time));
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, TestBrainMob>) -> bool {
        true
    }
}
