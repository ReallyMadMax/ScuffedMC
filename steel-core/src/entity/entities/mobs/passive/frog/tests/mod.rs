//! Frog variants, breeding, tongue attacks, croaking and long jumps.

mod brain;
mod loot;
mod variant;

use std::ops::RangeInclusive;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::FrogEntity;
use crate::behavior::init_behaviors;
use crate::entity::{
    AgeableMob, Entity, EntityBase, EntitySpawnReason, LivingEntity, LivingEntityBase, Mob,
    MobBase, PathfinderMob, next_entity_id,
};
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const FLOOR_Y: i32 = 60;
/// Water fills `x < POOL_EDGE_X` at floor level.
const POOL_EDGE_X: i32 = 4;

/// A stone floor at [`FLOOR_Y`] with a one-block-deep pool west of [`POOL_EDGE_X`].
fn meadow(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(
                world,
                BlockPos::new(x, FLOOR_Y - 1, z),
                &vanilla_blocks::STONE,
            );
            let surface = if x < POOL_EDGE_X {
                &vanilla_blocks::WATER
            } else {
                &vanilla_blocks::STONE
            };
            set(world, BlockPos::new(x, FLOOR_Y, z), surface);
        }
    }
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// Walls `height` blocks high around the floor area `x_range` × `z_range`, both inclusive.
fn pen(
    world: &Arc<World>,
    x_range: RangeInclusive<i32>,
    z_range: RangeInclusive<i32>,
    height: i32,
) {
    for x in x_range.clone() {
        for z in z_range.clone() {
            let on_edge = x == *x_range.start()
                || x == *x_range.end()
                || z == *z_range.start()
                || z == *z_range.end();
            if !on_edge {
                continue;
            }
            for y in FLOOR_Y + 1..=FLOOR_Y + height {
                set(world, BlockPos::new(x, y, z), &vanilla_blocks::STONE);
            }
        }
    }
}

/// Spawns a frog on the floor as natural spawning would, without a baby age roll.
fn spawn_frog(world: &Arc<World>, position: DVec3) -> Arc<FrogEntity> {
    let frog = Arc::new(FrogEntity::new(
        &vanilla_entities::FROG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    let difficulty = world.get_current_difficulty_at(frog.block_position());
    let _ = frog.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    // Vanilla rolls a 5% baby age even for frogs, which have no baby stage.
    AgeableMob::set_age(frog.as_ref(), 0);
    world
        .try_add_entity(Arc::<FrogEntity>::clone(&frog))
        .expect("the frog attaches to the loaded chunk");
    frog
}

fn on_floor(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, f64::from(FLOOR_Y + 1), z)
}

fn tick(world: &World, frogs: &[&Arc<FrogEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for frog in frogs {
        Arc::<FrogEntity>::clone(frog).tick();
    }
}

/// Ticks `frogs` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    frogs: &[&Arc<FrogEntity>],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, frogs);
        done()
    })
}

/// A stationary living mob of any type, standing in for slimes and magma cubes.
struct TestPrey {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

crate::entity::impl_test_downcast_type!(TestPrey);

impl TestPrey {
    fn spawn(world: &Arc<World>, entity_type: EntityTypeRef, position: DVec3) -> Arc<Self> {
        let prey = Arc::new(Self {
            base: EntityBase::new(
                next_entity_id(),
                position,
                entity_type.dimensions,
                Weak::clone(&Arc::downgrade(world)),
            ),
            entity_type,
            living_base: LivingEntityBase::new(entity_type),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        });
        world
            .try_add_entity(Arc::<Self>::clone(&prey))
            .expect("the prey attaches to the loaded chunk");
        prey
    }
}

impl Entity for TestPrey {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }
}

impl LivingEntity for TestPrey {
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

impl Mob for TestPrey {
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

impl PathfinderMob for TestPrey {}
