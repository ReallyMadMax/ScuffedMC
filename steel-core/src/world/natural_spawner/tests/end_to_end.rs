//! Natural spawning through full world ticks of a generated superflat world.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{vanilla_blocks, vanilla_entities};
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::packs::move_world_spawn;
use super::{add_player, init};
use crate::entity::RemovalReason;
use crate::entity::entities::mobs::hostile::cube_mobs::SlimeEntity;
use crate::test_support::{advance_test_game_time_to, fresh_flat_test_world, tick_test_world};
use crate::world::{LevelReader as _, World};

/// A seed-0 slime chunk, under the middle of the roof.
const SLIME_CHUNK: ChunkPos = ChunkPos::new(-2, 0);
/// The roof covers the chunks within this many chunks of [`SLIME_CHUNK`], so sky light
/// cannot reach the middle one sideways.
const ROOF_RADIUS: i32 = 1;
/// The roof sits this many blocks above the grass.
const ROOF_HEIGHT: i32 = 5;
/// Load and simulation distance; every chunk of the test spawns.
const DISTANCE: u8 = 4;
/// Vanilla's persistent spawn cadence, in ticks.
const PERSISTENT_INTERVAL: i64 = 400;
/// Persistent ticks to run, each followed by [`TICKS_BETWEEN`] ordinary ticks.
const PERSISTENT_ROUNDS: i64 = 5;
const TICKS_BETWEEN: u64 = 20;
/// How long the world may take to generate and light before the test gives up. Only a
/// guard against a world that never gets ready: unloaded, it takes about a second.
const WARMUP_TIMEOUT: Duration = Duration::from_mins(2);
/// Real time between warm-up ticks, for background generation and lighting.
const WARMUP_TICK_PAUSE: Duration = Duration::from_millis(10);
/// How far, in blocks, a mob may move in the tick it spawns.
const MOVE_TOLERANCE: f64 = 1.0;

/// The grass surface of the default superflat layers.
fn grass_y(world: &World) -> i32 {
    world.get_min_y() + 3
}

fn chunk_area(center: ChunkPos, radius: i32) -> impl Iterator<Item = ChunkPos> {
    (center.0.x - radius..=center.0.x + radius).flat_map(move |x| {
        (center.0.y - radius..=center.0.y + radius).map(move |z| ChunkPos::new(x, z))
    })
}

/// Ticks `world` with its game clock frozen until `ready` holds, returning the ticks run.
///
/// Generation and lighting run in the background, on one thread every test world shares,
/// so they take however many ticks the machine's load makes them take. A tick budget,
/// which also had to stay below the first persistent tick, ran out under a busy test
/// suite. Frozen ticks still load and light chunks but leave the clock, and with it the
/// spawn schedule, where it was.
fn warm_up(world: &Arc<World>, ready: impl Fn() -> bool) -> u64 {
    let deadline = Instant::now() + WARMUP_TIMEOUT;
    let mut ticks = 0;
    loop {
        tick_test_world(world, ticks, false);
        ticks += 1;
        if ready() {
            return ticks;
        }
        assert!(Instant::now() < deadline, "the test world never got ready");
        thread::sleep(WARMUP_TICK_PAUSE);
    }
}

/// Roofs the chunks around [`SLIME_CHUNK`] over a stone floor, then waits for the dark.
/// Returns the ticks it took.
fn build_roof(world: &Arc<World>) -> u64 {
    let stone = vanilla_blocks::STONE.default_state();
    for chunk in chunk_area(SLIME_CHUNK, ROOF_RADIUS) {
        for x in 0..16 {
            for z in 0..16 {
                // Bats spawn on stone, not grass.
                let floor = BlockPos::new(chunk.0.x * 16 + x, grass_y(world), chunk.0.y * 16 + z);
                assert!(world.set_block(floor, stone, UpdateFlags::UPDATE_ALL));
                assert!(world.set_block(
                    floor.above_n(ROOF_HEIGHT),
                    stone,
                    UpdateFlags::UPDATE_ALL
                ));
            }
        }
    }
    let under_roof = BlockPos::new(
        SLIME_CHUNK.0.x * 16 + 8,
        grass_y(world) + 1,
        SLIME_CHUNK.0.y * 16 + 8,
    );
    warm_up(world, || world.raw_brightness(under_roof, 0) == 0)
}

/// Runs the persistent rounds, recording where each mob was first seen.
///
/// Mobs spawned while the world warmed up have wandered since, so they are discarded first.
fn run_spawning_rounds(
    world: &Arc<World>,
    mut ticks: u64,
) -> FxHashMap<i32, (EntityTypeRef, DVec3)> {
    for entity in world.entity_manager().get_accessible_entities() {
        if entity.is_mob() && entity.entity_type() != &vanilla_entities::PLAYER {
            entity.set_removed(RemovalReason::Discarded);
        }
    }
    let mut first_seen = FxHashMap::default();
    // A zombie's chicken jockey spawns with the zombie, in the dark, so mounts are left
    // out.
    let mut mounts = FxHashSet::default();
    for round in 1..=PERSISTENT_ROUNDS {
        advance_test_game_time_to(world, round * PERSISTENT_INTERVAL - 1);
        for _ in 0..=TICKS_BETWEEN {
            tick_test_world(world, ticks, true);
            ticks += 1;
            for entity in world.entity_manager().get_accessible_entities() {
                if !entity.passengers().is_empty() {
                    mounts.insert(entity.id());
                }
                if entity.is_mob()
                    && !entity.is_removed()
                    && entity.entity_type() != &vanilla_entities::PLAYER
                    && !mounts.contains(&entity.id())
                {
                    first_seen
                        .entry(entity.id())
                        .or_insert((entity.entity_type(), entity.position()));
                }
            }
        }
    }
    first_seen
}

/// The overworld's monster spawn light test never passes brighter than this.
const MONSTER_MAX_SPAWN_LIGHT: u8 = 7;

#[test]
fn a_superflat_overworld_with_a_player_fills_with_vanilla_spawns() {
    init();
    let fixture = fresh_flat_test_world("natural_spawner_end_to_end", DISTANCE);
    let world = &fixture.world;
    assert_eq!(world.seed(), 0);
    assert!(SlimeEntity::is_slime_chunk(SLIME_CHUNK, 0));
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    let surface = grass_y(world) + 1;
    add_player(
        world,
        DVec3::new(8.5, f64::from(surface), 8.5),
        GameType::Survival,
    );

    let area = || chunk_area(ChunkPos::new(0, 0), i32::from(DISTANCE) - 1);
    let mut ticks = warm_up(world, || {
        area().all(|chunk| world.can_spawn_entities_in_chunk(chunk))
    });
    assert_eq!(
        world
            .get_block_state(BlockPos::new(8, grass_y(world), 8))
            .get_block(),
        &vanilla_blocks::GRASS_BLOCK
    );

    ticks += build_roof(world);
    let first_seen = run_spawning_rounds(world, ticks);

    let creatures = [
        &vanilla_entities::COW,
        &vanilla_entities::SHEEP,
        &vanilla_entities::PIG,
        &vanilla_entities::CHICKEN,
        &vanilla_entities::HORSE,
        &vanilla_entities::DONKEY,
    ];
    let roof = |chunk: ChunkPos| {
        (chunk.0.x - SLIME_CHUNK.0.x).abs() <= ROOF_RADIUS
            && (chunk.0.y - SLIME_CHUNK.0.y).abs() <= ROOF_RADIUS
    };
    // A mob is first seen after its spawn tick's entity tick, so it may have moved a little.
    let near = |position: DVec3| {
        [-MOVE_TOLERANCE, 0.0, MOVE_TOLERANCE]
            .into_iter()
            .flat_map(move |dx| {
                [-MOVE_TOLERANCE, 0.0, MOVE_TOLERANCE]
                    .into_iter()
                    .map(move |dz| DVec3::new(position.x + dx, position.y, position.z + dz))
            })
    };
    let mut counts: FxHashMap<&str, usize> = FxHashMap::default();
    for (entity_type, position) in first_seen.values() {
        let chunks = || near(*position).map(ChunkPos::from_entity_pos);
        if creatures.contains(entity_type) {
            assert!(
                near(*position).any(|nearby| {
                    let block = BlockPos::containing(nearby.x, nearby.y, nearby.z);
                    world.raw_brightness(block, 0) > 8
                }),
                "{} spawned in the dark at {position:?}",
                entity_type.key
            );
            *counts.entry("creature").or_default() += 1;
        } else if *entity_type == &vanilla_entities::BAT {
            assert!(
                chunks().any(roof),
                "bats spawn under the roof, not at {position:?}"
            );
            *counts.entry("bat").or_default() += 1;
        } else if [
            &vanilla_entities::ZOMBIE_HORSE,
            &vanilla_entities::ZOMBIE,
            &vanilla_entities::ZOMBIE_VILLAGER,
            &vanilla_entities::SKELETON,
            &vanilla_entities::CREEPER,
            &vanilla_entities::SPIDER,
            &vanilla_entities::ENDERMAN,
            &vanilla_entities::WITCH,
        ]
        .contains(entity_type)
        {
            // The plains monster list's implemented members spawn in the dark.
            assert!(
                near(*position).any(|nearby| {
                    let block = BlockPos::containing(nearby.x, nearby.y, nearby.z);
                    world.raw_brightness(block, 0) <= MONSTER_MAX_SPAWN_LIGHT
                }),
                "{} spawned in the light at {position:?}",
                entity_type.key
            );
            if *entity_type == &vanilla_entities::ZOMBIE {
                *counts.entry("zombie").or_default() += 1;
            }
        } else if *entity_type == &vanilla_entities::SLIME {
            assert!(
                chunks().any(|chunk| SlimeEntity::is_slime_chunk(chunk, world.seed())),
                "slimes spawn in slime chunks, not at {position:?}"
            );
            *counts.entry("slime").or_default() += 1;
        } else {
            panic!("unexpected {} at {position:?}", entity_type.key);
        }
    }
    for kind in ["creature", "bat", "slime", "zombie"] {
        assert!(counts.contains_key(kind), "no {kind} spawned: {counts:?}");
    }
}
