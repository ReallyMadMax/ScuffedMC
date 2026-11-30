//! A goat on a stone floor: the body the POI and walking behavior tests drive.

use std::ops::RangeInclusive;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::poi::PoiTypeRef;
use steel_registry::{RegistryEntry as _, init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, GlobalPos};

use super::{BehaviorContext, BehaviorControl};
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::memory::MemoryKey;
use crate::entity::ai::brain::{ActivityData, Brain, BrainProvider};
use crate::entity::entities::GoatEntity;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity, next_entity_id};
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

/// The floor's top block layer; bodies stand one block higher.
pub(super) const FLOOR_Y: i32 = 63;
/// Generous bound on the ticks a test waits for a randomly timed start.
pub(super) const TICK_LIMIT: i64 = 2_000;
/// Blocks per chunk side.
const CHUNK_SIZE: i32 = 16;

/// A brain provider registering only `memories`, with no sensors or behaviors.
pub(super) const fn memories_only(memories: &'static [MemoryKey]) -> BrainProvider<GoatEntity> {
    BrainProvider::with_memories(memories, &[], Vec::<ActivityData<GoatEntity>>::new)
}

/// A position standing on the floor.
pub(super) fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

/// A test world with a stone floor and one goat standing on it.
pub(super) struct Fixture {
    world_fixture: TestWorld,
    pub(super) goat: Arc<GoatEntity>,
    entity: SharedEntity,
}

impl Fixture {
    /// A goat at `position` on a stone floor covering the chunks `chunks_x` at chunk
    /// z 0, with a brain from `provider`. The world is never ticked.
    pub(super) fn new(
        key: &'static str,
        provider: &'static BrainProvider<GoatEntity>,
        chunks_x: RangeInclusive<i32>,
        position: DVec3,
    ) -> Self {
        init_vanilla_registry();
        init_behaviors();
        let world_fixture = fresh_test_world(key);
        let world = &world_fixture.world;
        for chunk_x in chunks_x.clone() {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, 0));
        }
        let floor_x = chunks_x.start() * CHUNK_SIZE..=(chunks_x.end() + 1) * CHUNK_SIZE - 1;
        for x in floor_x {
            for z in 0..CHUNK_SIZE {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    vanilla_blocks::STONE.default_state(),
                    UpdateFlags::UPDATE_CLIENTS
                ));
            }
        }
        let goat = Arc::new(GoatEntity::new(
            &vanilla_entities::GOAT,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        ));
        goat.set_on_ground(true);
        provider.make_brain(goat.living_base().brain());
        let entity: SharedEntity = Arc::<GoatEntity>::clone(&goat);
        // In the world, block changes reach the goat's navigation caches.
        world
            .try_add_entity(Arc::clone(&entity))
            .expect("the goat attaches to the loaded chunk");
        Self {
            world_fixture,
            goat,
            entity,
        }
    }

    pub(super) fn world(&self) -> &Arc<World> {
        &self.world_fixture.world
    }

    pub(super) fn brain(&self) -> &Brain {
        self.goat.living_base().brain()
    }

    pub(super) fn game_time(&self) -> i64 {
        self.world().game_time()
    }

    /// The arguments a behavior receives for the goat at the current time.
    pub(super) fn ctx(&self) -> BehaviorContext<'_, GoatEntity> {
        BehaviorContext {
            world: self.world(),
            body: &self.goat,
            entity: &self.entity,
            game_time: self.game_time(),
        }
    }

    /// Advances the clock one tick, then tries to start `behavior`, stopping it again
    /// when it started.
    pub(super) fn try_start(&self, behavior: &mut impl BehaviorControl<GoatEntity>) -> bool {
        advance_test_game_time_to(self.world(), self.game_time() + 1);
        let ctx = self.ctx();
        let started = behavior.try_start(&ctx);
        if started {
            behavior.tick_or_stop(&ctx);
        }
        started
    }

    /// Tries to start `behavior` every tick until it does, returning that game time.
    pub(super) fn run_until_started(&self, behavior: &mut impl BehaviorControl<GoatEntity>) -> i64 {
        for _ in 0..TICK_LIMIT {
            if self.try_start(behavior) {
                return self.game_time();
            }
        }
        panic!("the behavior never started");
    }

    pub(super) fn set_block(&self, pos: BlockPos, state: BlockStateId) {
        assert!(
            self.world()
                .set_block(pos, state, UpdateFlags::UPDATE_CLIENTS)
        );
    }

    /// Registers a POI of `poi_type` at `pos` without placing its block.
    pub(super) fn add_poi(&self, pos: BlockPos, poi_type: PoiTypeRef) {
        self.world()
            .poi_storage
            .lock()
            .add(pos, poi_type.id(), poi_type.ticket_count);
    }

    /// `pos` in this world's dimension.
    pub(super) fn here(&self, pos: BlockPos) -> GlobalPos {
        GlobalPos::new(self.world().key.clone(), pos)
    }
}
