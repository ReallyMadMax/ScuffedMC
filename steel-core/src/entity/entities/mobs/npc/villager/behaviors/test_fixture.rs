//! A stone floor in one loaded chunk: the world the villager behavior tests drive.
//!
//! The world is never ticked; tests advance the clock and drive one behavior at a time.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::poi::PoiTypeRef;
use steel_registry::{RegistryEntry as _, init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Downcast as _, GlobalPos, WorldAabb};

use super::super::VillagerEntity;
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::ai::brain::Brain;
use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities,
};
use crate::entity::entities::ItemEntity;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity, init_entities, next_entity_id};
use crate::inventory::container::Container as _;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The floor's top block layer; bodies stand one block higher.
pub(super) const FLOOR_Y: i32 = 63;
/// Generous bound on the ticks a test waits for a randomly timed start.
pub(super) const TICK_LIMIT: i64 = 2_000;
/// Blocks per chunk side.
const CHUNK_SIZE: i32 = 16;

/// A position standing on the floor.
pub(super) fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

/// A villager in the fixture's world and its shared allocation.
pub(super) struct TestVillager {
    pub(super) villager: Arc<VillagerEntity>,
    pub(super) entity: SharedEntity,
}

impl TestVillager {
    pub(super) fn brain(&self) -> &Brain {
        self.villager.living_base().brain()
    }

    /// A brain memory handle on this villager.
    pub(super) fn handle(&self) -> LivingEntityHandle {
        handle(&self.entity)
    }

    /// Puts `stack` into the villager's inventory.
    pub(super) fn give(&self, stack: ItemStack) {
        let mut stack = stack;
        assert!(
            self.villager
                .abstract_villager_base()
                .inventory()
                .lock()
                .add(&mut stack),
            "the inventory has room"
        );
    }

    /// How many items the villager's inventory holds that match `item`.
    pub(super) fn count(&self, item: ItemRef) -> i32 {
        self.villager
            .abstract_villager_base()
            .inventory()
            .lock()
            .items()
            .iter()
            .filter(|stack| stack.is(item))
            .map(ItemStack::count)
            .sum()
    }

    /// Makes `others` the villager's visible living entities, in order.
    pub(super) fn sees(&self, others: &[&SharedEntity]) {
        self.brain().set_memory(
            &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
            NearestVisibleLivingEntities::new(Self::list(others)),
        );
    }

    /// Makes `others` the villager's nearest living entities, in order.
    pub(super) fn senses(&self, others: &[&SharedEntity]) {
        self.brain()
            .set_memory(&memory::NEAREST_LIVING_ENTITIES, Self::list(others));
    }

    fn list(others: &[&SharedEntity]) -> LivingEntityList {
        LivingEntityList::new(others.iter().map(|entity| handle(entity)).collect())
    }
}

/// A brain memory handle on `entity`.
pub(super) fn handle(entity: &SharedEntity) -> LivingEntityHandle {
    LivingEntityHandle::new(Arc::clone(entity)).expect("test entities are living")
}

/// A test world with a stone floor covering chunk (0, 0).
pub(super) struct Fixture {
    world_fixture: TestWorld,
}

impl Fixture {
    pub(super) fn new(key: &'static str) -> Self {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        init_entities();
        let world_fixture = fresh_test_world(key);
        let world = &world_fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    vanilla_blocks::STONE.default_state(),
                    UpdateFlags::UPDATE_CLIENTS
                ));
            }
        }
        Self { world_fixture }
    }

    pub(super) fn world(&self) -> &Arc<World> {
        &self.world_fixture.world
    }

    pub(super) fn game_time(&self) -> i64 {
        self.world().game_time()
    }

    /// Advances the clock by `ticks`.
    pub(super) fn advance(&self, ticks: i64) {
        advance_test_game_time_to(self.world(), self.game_time() + ticks);
    }

    /// An adult villager at `position`, added to the world.
    pub(super) fn spawn_villager(&self, position: DVec3) -> TestVillager {
        let villager = Arc::new(VillagerEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            position,
            Arc::downgrade(self.world()),
        ));
        villager.set_on_ground(true);
        let entity: SharedEntity = Arc::<VillagerEntity>::clone(&villager);
        self.world()
            .try_add_entity(Arc::clone(&entity))
            .expect("the villager attaches to the loaded chunk");
        TestVillager { villager, entity }
    }

    /// A player at `position`, added to the world.
    pub(super) fn spawn_player(&self, position: DVec3) -> Arc<Player> {
        let player =
            TestPlayerBuilder::new(Arc::clone(self.world()), "Customer", next_entity_id()).build();
        player.set_client_loaded(true);
        assert!(player.try_set_position(position).is_ok());
        assert!(
            self.world()
                .add_player(Arc::clone(&player), ResetReason::InitialJoin)
        );
        player
    }

    /// The arguments a behavior receives for `villager` at the current time.
    pub(super) fn ctx<'a>(
        &'a self,
        villager: &'a TestVillager,
    ) -> BehaviorContext<'a, VillagerEntity> {
        BehaviorContext {
            world: self.world(),
            body: &villager.villager,
            entity: &villager.entity,
            game_time: self.game_time(),
        }
    }

    /// Advances the clock one tick and tries to start `behavior`.
    pub(super) fn try_start(
        &self,
        villager: &TestVillager,
        behavior: &mut impl BehaviorControl<VillagerEntity>,
    ) -> bool {
        self.advance(1);
        behavior.try_start(&self.ctx(villager))
    }

    /// Tries to start `behavior` every tick until it does, returning that game time.
    pub(super) fn run_until_started(
        &self,
        villager: &TestVillager,
        behavior: &mut impl BehaviorControl<VillagerEntity>,
    ) -> i64 {
        for _ in 0..TICK_LIMIT {
            if self.try_start(villager, behavior) {
                return self.game_time();
            }
        }
        panic!("the behavior never started");
    }

    /// Advances the clock one tick and ticks the running `behavior`, or stops it.
    pub(super) fn tick(
        &self,
        villager: &TestVillager,
        behavior: &mut impl BehaviorControl<VillagerEntity>,
    ) {
        self.advance(1);
        behavior.tick_or_stop(&self.ctx(villager));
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

    /// Every entity of `entity_type` in the loaded chunk.
    pub(super) fn entities_of(&self, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
        self.world()
            .get_entities_in_aabb_matching(&Self::bounds(), |entity| {
                entity.entity_type() == entity_type
            })
    }

    /// Every item stack lying in the world.
    pub(super) fn dropped_items(&self) -> Vec<ItemStack> {
        self.world()
            .get_entities_in_aabb_matching(&Self::bounds(), |entity| {
                entity.entity_type() == &vanilla_entities::ITEM
            })
            .iter()
            .filter_map(|entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .map(ItemEntity::get_item)
            })
            .collect()
    }

    /// The loaded chunk above the floor.
    fn bounds() -> WorldAabb {
        WorldAabb::new(
            0.0,
            f64::from(FLOOR_Y),
            0.0,
            f64::from(CHUNK_SIZE),
            f64::from(FLOOR_Y + CHUNK_SIZE),
            f64::from(CHUNK_SIZE),
        )
    }
}
