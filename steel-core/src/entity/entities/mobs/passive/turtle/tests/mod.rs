//! Turtle homes, eggs, growth, lightning, movement and spawning.

mod ai;
mod core;

use std::io::Cursor;
use std::ops::RangeInclusive;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::TurtleEntity;
use crate::behavior::init_behaviors;
use crate::entity::{Entity, SharedEntity, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The deepest sea floor; water fills the sea west of [`SHORE_X`] up to [`SEA_TOP_Y`].
const SEA_FLOOR_Y: i32 = 56;
/// The top of the water, one below the test world's sea level of 63.
const SEA_TOP_Y: i32 = 62;
/// Turtles stand on the beach east of [`SHORE_X`] at this height, level with the water's
/// top block, so a turtle floating at the surface swims straight onto the sand. A beach one
/// block higher would need a step up, which floating turtles cannot take (vanilla's turtle
/// `travelInWater` has no ledge hop), stalling trips at the shore at random.
const BEACH_Y: i32 = SEA_TOP_Y;
const SHORE_X: i32 = 8;
/// The beach chunks reach `x < BEACH_CHUNKS * 16`, and one chunk beyond `0..16` on z.
const BEACH_CHUNKS: i32 = 3;
const BEACH_Z_CHUNKS: RangeInclusive<i32> = -1..=1;
/// Sand walls this thick line the loaded area's edges, above the water. Vanilla reports no
/// fluid contact within a block of an unloaded chunk, so a turtle swimming there would sink
/// to the floor and crawl.
const EDGE_WALL_THICKNESS: i32 = 2;
const EDGE_WALL_TOP_Y: i32 = SEA_TOP_Y + 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A sea west of [`SHORE_X`] sloping up to a sand beach east of it, across
/// [`BEACH_CHUNKS`] chunks along x and [`BEACH_Z_CHUNKS`] along z, walled in at the edges.
fn beach(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in 0..BEACH_CHUNKS {
        for chunk_z in BEACH_Z_CHUNKS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    let (min_x, max_x) = (0, BEACH_CHUNKS * 16 - 1);
    let (min_z, max_z) = (
        BEACH_Z_CHUNKS.start() * 16,
        (BEACH_Z_CHUNKS.end() + 1) * 16 - 1,
    );
    for x in min_x..=max_x {
        // The sea floor rises a block per block towards the shore, like a real beach.
        let floor_top = (BEACH_Y - 2 - (SHORE_X - 1 - x)).clamp(SEA_FLOOR_Y, BEACH_Y - 1);
        for z in min_z..=max_z {
            let edge = x < min_x + EDGE_WALL_THICKNESS
                || x > max_x - EDGE_WALL_THICKNESS
                || z < min_z + EDGE_WALL_THICKNESS
                || z > max_z - EDGE_WALL_THICKNESS;
            let top = if edge { EDGE_WALL_TOP_Y } else { SEA_TOP_Y };
            for y in SEA_FLOOR_Y..=top {
                let block = if edge || y <= floor_top {
                    &vanilla_blocks::SAND
                } else if x < SHORE_X {
                    &vanilla_blocks::WATER
                } else {
                    continue;
                };
                set(world, BlockPos::new(x, y, z), block);
            }
        }
    }
    fixture
}

/// Standing on the beach at block column `x`, `z`.
fn on_beach(x: i32, z: i32) -> DVec3 {
    DVec3::new(f64::from(x) + 0.5, f64::from(BEACH_Y), f64::from(z) + 0.5)
}

/// Swimming in the sea at block column `x`, `z`.
fn in_sea(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(SEA_TOP_Y - 2),
        f64::from(z) + 0.5,
    )
}

/// Adds a fresh adult turtle at `position`, its home where it stands.
fn turtle(world: &Arc<World>, position: DVec3) -> Arc<TurtleEntity> {
    let turtle = Arc::new(TurtleEntity::new(
        &vanilla_entities::TURTLE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    turtle.set_home_pos(turtle.block_position());
    world
        .try_add_entity(Arc::<TurtleEntity>::clone(&turtle))
        .expect("the turtle attaches to the loaded chunk");
    turtle
}

fn tick(world: &World, turtles: &[&Arc<TurtleEntity>]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for turtle in turtles {
        let entity: SharedEntity = Arc::<TurtleEntity>::clone(turtle);
        entity.tick();
    }
}

/// Ticks `turtles` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    turtles: &[&Arc<TurtleEntity>],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, turtles);
        done()
    })
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Beachgoer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

/// Saves `entity` and loads the saved NBT into `into`, returning the NBT.
fn save_and_load(entity: &dyn Entity, into: &dyn Entity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    entity.save_additional(&mut nbt);
    load(into, &nbt);
    nbt
}

fn load(into: &dyn Entity, nbt: &NbtCompound) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    into.load_additional((&borrowed).into());
}
