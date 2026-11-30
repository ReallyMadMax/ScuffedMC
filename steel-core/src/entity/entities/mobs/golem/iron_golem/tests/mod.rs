//! Iron golem combat, anger, repair and saving.

mod anger;
mod combat;
mod flower;
mod repair;
mod saving;
mod village;

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::IronGolemEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::{
    Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase, Monster, PathfinderMob,
    SharedEntity, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The floor's top layer; mobs stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;

/// A loaded field of stone whose top is at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
    fixture
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

fn spawn_golem(world: &Arc<World>, position: DVec3) -> Arc<IronGolemEntity> {
    let golem = Arc::new(IronGolemEntity::new(
        &vanilla_entities::IRON_GOLEM,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<IronGolemEntity>::clone(&golem))
        .expect("the golem attaches to the loaded chunk");
    golem
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Villager", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn interact(player: &Player, golem: &IronGolemEntity) -> InteractionResult {
    player.interact_on(golem, InteractionHand::MainHand, DVec3::ZERO)
}

/// Advances the clock and ticks `golem` once, as the world's entity tick does.
fn tick(world: &World, golem: &Arc<IronGolemEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    golem.advance_tick_count();
    Arc::<IronGolemEntity>::clone(golem).tick();
}

/// Ticks `golem` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    golem: &Arc<IronGolemEntity>,
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, golem);
        done()
    })
}

fn is_target(golem: &IronGolemEntity, entity: &dyn Entity) -> bool {
    golem
        .target()
        .is_some_and(|target| target.id() == entity.id())
}

/// A hostile mob of the vanilla creeper type, which Steel does not implement yet.
struct TestCreeper {
    base: EntityBase,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

crate::entity::impl_test_downcast_type!(TestCreeper);

impl TestCreeper {
    const ENTITY_TYPE: EntityTypeRef = &vanilla_entities::CREEPER;

    fn spawn(world: &Arc<World>, position: DVec3) -> Arc<Self> {
        let living_base = LivingEntityBase::new(Self::ENTITY_TYPE);
        let creeper = Arc::new(Self {
            base: EntityBase::new(
                next_entity_id(),
                position,
                Self::ENTITY_TYPE.dimensions,
                Arc::downgrade(world),
            ),
            living_base,
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(0.0),
        });
        creeper.set_health(creeper.get_max_health());
        world
            .try_add_entity(Arc::<Self>::clone(&creeper))
            .expect("the creeper attaches to the loaded chunk");
        creeper
    }
}

impl Entity for TestCreeper {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        Self::ENTITY_TYPE
    }
}

impl LivingEntity for TestCreeper {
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

impl Mob for TestCreeper {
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

impl PathfinderMob for TestCreeper {}

impl Monster for TestCreeper {}

/// Shares `entity` as the world holds it.
fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}
