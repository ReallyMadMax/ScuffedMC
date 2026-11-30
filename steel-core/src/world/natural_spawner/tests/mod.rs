//! Natural spawning in real test worlds.

mod amphibians;
mod armadillos_and_goats;
mod caps;
mod chunk_generation;
mod despawn;
mod end_to_end;
mod equine;
mod mammals;
mod packs;
mod structures;
mod tamables;
mod tick;
mod water;

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::locks::SyncMutex;
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos};

use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::chunk::chunk_holder::{ChunkHolder, TickingReadiness};
use crate::chunk::chunk_ticket_manager::ChunkTicketLevel;
use crate::entity::{
    ENTITIES, Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase, SharedEntity,
    init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// The top of the test floor; mobs stand one block above it.
pub(super) const FLOOR_Y: i32 = 63;

pub(super) fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

/// Loads `pos` as an entity-ticking Full chunk whose every section is `biome`.
pub(super) fn insert_entity_ticking_chunk(
    world: &Arc<World>,
    pos: ChunkPos,
    biome: BiomeRef,
) -> Arc<ChunkHolder> {
    let holder = insert_ready_full_chunk_with_biome(world, pos, biome);
    holder.set_simulation_level(Some(ChunkTicketLevel::ENTITY_TICKING_CHUNK));
    holder.transition_ticking_readiness(TickingReadiness::EntityTicking);
    world.update_entity_chunk_visibility(pos, holder.entity_visibility());
    holder
}

/// A world whose chunks within `radius` of chunk (0, 0) are entity ticking and `biome`.
pub(super) fn loaded_world(key: &'static str, biome: BiomeRef, radius: i32) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    for x in -radius..=radius {
        for z in -radius..=radius {
            insert_entity_ticking_chunk(&fixture.world, ChunkPos::new(x, z), biome);
        }
    }
    fixture
}

/// Lays a layer of `state` across `chunk` at [`FLOOR_Y`].
pub(super) fn fill_floor(world: &Arc<World>, chunk: ChunkPos, state: BlockStateId) {
    fill_layer(world, chunk, FLOOR_Y, state);
}

/// Lays a layer of `state` across `chunk` at `y`.
pub(super) fn fill_layer(world: &Arc<World>, chunk: ChunkPos, y: i32, state: BlockStateId) {
    for x in 0..16 {
        for z in 0..16 {
            let pos = BlockPos::new(chunk.0.x * 16 + x, y, chunk.0.y * 16 + z);
            assert!(world.set_block(pos, state, UpdateFlags::UPDATE_CLIENTS));
        }
    }
}

/// Adds a player of `game_type` at `position`.
pub(super) fn add_player(world: &Arc<World>, position: DVec3, game_type: GameType) -> Arc<Player> {
    let player: Arc<Player> =
        TestPlayerBuilder::new(Arc::clone(world), "spawner_test", next_entity_id()).build();
    player.restore_game_modes(game_type, None);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

/// Creates and adds a fresh `entity_type` at `position`.
pub(super) fn add_entity(
    world: &Arc<World>,
    entity_type: EntityTypeRef,
    position: DVec3,
) -> SharedEntity {
    let Some(entity) = ENTITIES.create(entity_type, position, Arc::downgrade(world)) else {
        panic!("{} has a factory", entity_type.key);
    };
    world
        .try_add_entity(Arc::clone(&entity))
        .expect("the entity's chunk is loaded");
    entity
}

/// A bare mob of any type, standing in for types Steel has not implemented.
pub(super) struct StandInMob {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

impl StandInMob {
    /// Adds a stand-in of `entity_type` at `position`.
    pub(super) fn add(
        world: &Arc<World>,
        entity_type: EntityTypeRef,
        position: DVec3,
    ) -> Arc<Self> {
        let mob = Arc::new(Self {
            base: EntityBase::new(
                next_entity_id(),
                position,
                entity_type.dimensions,
                Arc::downgrade(world),
            ),
            entity_type,
            living_base: LivingEntityBase::new(entity_type),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        });
        world
            .try_add_entity(Arc::<Self>::clone(&mob))
            .expect("the stand-in's chunk is loaded");
        mob
    }

    /// A stand-in that is in no world.
    pub(super) fn detached(entity_type: EntityTypeRef, position: DVec3) -> Self {
        Self {
            base: EntityBase::new(
                next_entity_id(),
                position,
                entity_type.dimensions,
                Weak::new(),
            ),
            entity_type,
            living_base: LivingEntityBase::new(entity_type),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        }
    }
}

crate::entity::impl_test_downcast_type!(StandInMob);

impl Entity for StandInMob {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }
}

impl LivingEntity for StandInMob {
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

impl Mob for StandInMob {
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

/// A position standing on the floor at block `(x, z)`.
pub(super) fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// A stone block state, the default test floor.
pub(super) fn stone() -> BlockStateId {
    vanilla_blocks::STONE.default_state()
}
