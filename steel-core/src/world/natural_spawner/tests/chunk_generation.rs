//! The creatures chunk generation places, through a real worldgen region.

use std::cmp::Ordering;
use std::sync::Arc;

use steel_registry::biome::BiomeRef;
use steel_registry::{
    RegistryEntry, vanilla_biomes, vanilla_blocks, vanilla_dimension_types, vanilla_entities,
    vanilla_game_rules,
};
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos};

use super::{FLOOR_Y, init};
use crate::chunk::Chunk;
use crate::chunk::chunk_generation_task::StaticCache2D;
use crate::chunk::chunk_holder::ChunkHolder;
use crate::chunk::chunk_pyramid::GENERATION_PYRAMID;
use crate::chunk::chunk_ticket_manager::ChunkTicketLevel;
use crate::chunk::paletted_container::{BiomePalette, BlockPalette};
use crate::chunk::section::{ChunkSection, Sections};
use crate::chunk::status::ChunkStatus;
use crate::entity::SharedEntity;
use crate::test_support::{
    TestWorld, fresh_test_world_with_dimension_type, insert_ready_full_chunk,
};
use crate::world::World;
use crate::world::natural_spawner::NaturalSpawner;
use crate::worldgen::WorldGenRegion;
use crate::worldgen::generator::xoroshiro_worldgen_region_random;

const CENTER: ChunkPos = ChunkPos::new(0, 0);
/// Decoration seeds tried; about one chunk in ten gets a creature group.
const SEEDS: i64 = 200;
/// Odd multiplier spreading test seeds over the seed space.
const SEED_SPREAD: i64 = 0x5DEE_CE66_D1B5_4A33;

/// Proto chunks at `Light` around [`CENTER`], solid `floor` up to [`FLOOR_Y`], all `biome`.
struct GeneratingChunks {
    fixture: TestWorld,
    holders: Vec<Arc<ChunkHolder>>,
}

impl GeneratingChunks {
    fn new(key: &'static str, biome: BiomeRef, floor: BlockStateId) -> Self {
        init();
        let fixture = fresh_test_world_with_dimension_type(
            "natural_spawner",
            key,
            &vanilla_dimension_types::OVERWORLD,
        );
        let world = &fixture.world;
        let min_y = world.get_min_y();
        let height = world.get_height();
        let floor_section = usize::try_from((FLOOR_Y - min_y) / 16).unwrap_or(0);
        let biome_id = RegistryEntry::id(biome) as u16;
        let mut holders = Vec::new();
        for x in -1..=1 {
            for z in -1..=1 {
                let sections = (0..usize::try_from(height / 16).unwrap_or(0))
                    .map(|index| {
                        let state = match index.cmp(&floor_section) {
                            Ordering::Equal => floor,
                            Ordering::Less => vanilla_blocks::STONE.default_state(),
                            Ordering::Greater => vanilla_blocks::AIR.default_state(),
                        };
                        ChunkSection::new_with_biomes(
                            BlockPalette::Homogeneous(state),
                            BiomePalette::Homogeneous(biome_id),
                        )
                    })
                    .collect::<Vec<_>>()
                    .into_boxed_slice();
                let pos = ChunkPos::new(x, z);
                let holder = Arc::new(ChunkHolder::new(
                    pos,
                    ChunkTicketLevel::FULL_CHUNK,
                    Some(ChunkTicketLevel::FULL_CHUNK),
                    min_y,
                    height,
                ));
                holder.insert_chunk(
                    Chunk::new(
                        Sections::from_owned(sections),
                        pos,
                        min_y,
                        height,
                        Arc::downgrade(world),
                    ),
                    ChunkStatus::Light,
                );
                holders.push(holder);
            }
        }
        Self { fixture, holders }
    }

    fn world(&self) -> &Arc<World> {
        &self.fixture.world
    }

    /// Runs chunk-generation spawning for [`CENTER`] with a world seed derived from `seed`.
    ///
    /// The seeds are spread out: at chunk (0, 0) the decoration seed is the world seed, and
    /// the first draws of consecutive legacy seeds are nearly equal.
    fn spawn(&self, seed: i64) {
        let seed = seed.wrapping_mul(SEED_SPREAD);
        let step = GENERATION_PYRAMID.get_step_to(ChunkStatus::Spawn);
        let holders = self.holders.clone();
        let cache = Arc::new(StaticCache2D::create(0, 0, 1, move |x, z| {
            let index = usize::try_from((x + 1) * 3 + z + 1).unwrap_or(0);
            Arc::clone(&holders[index])
        }));
        let context = Arc::clone(&self.world().chunk_map.world_gen_context);
        let region = WorldGenRegion::new(
            self.world(),
            &context,
            step,
            &cache,
            CENTER,
            xoroshiro_worldgen_region_random(seed, CENTER),
        );
        let mut level_random = xoroshiro_worldgen_region_random(seed, CENTER);
        let source_pos = BlockPos::new(0, self.world().get_max_y(), 0);
        let mut random = LegacyRandom::from_seed(0);
        random.set_decoration_seed(seed, 0, 0);
        NaturalSpawner::spawn_mobs_for_chunk_generation(
            &region,
            &mut level_random,
            source_pos,
            CENTER,
            &mut random,
        );
    }

    /// The entities chunk generation stored in [`CENTER`].
    fn entities(&self) -> Vec<SharedEntity> {
        let Some(chunk) = self.holders[4].try_chunk(ChunkStatus::Empty) else {
            panic!("the center chunk is present");
        };
        chunk.get_entities()
    }
}

#[test]
fn chunk_generation_places_creature_groups_on_the_surface() {
    init();
    let chunks = GeneratingChunks::new(
        "chunk_generation_plains",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    for seed in 0..SEEDS {
        chunks.spawn(seed);
    }

    let entities = chunks.entities();
    assert!(!entities.is_empty(), "plains chunks start with creatures");
    for entity in &entities {
        let entity_type = entity.entity_type();
        assert!(
            [
                &vanilla_entities::COW,
                &vanilla_entities::SHEEP,
                &vanilla_entities::PIG,
                &vanilla_entities::CHICKEN,
                &vanilla_entities::HORSE,
                &vanilla_entities::DONKEY
            ]
            .contains(&entity_type),
            "unexpected {}",
            entity_type.key
        );
        let position = entity.position();
        // Vanilla clamps by the full width, keeping the box well inside the chunk.
        let width = f64::from(entity_type.dimensions.width);
        assert!(position.x >= width && position.x <= 16.0 - width);
        assert!(position.z >= width && position.z <= 16.0 - width);
        assert_eq!(position.y, f64::from(FLOOR_Y + 1));
    }
}

#[test]
fn chunk_generation_spawns_are_deterministic_per_seed() {
    init();
    let first = GeneratingChunks::new(
        "chunk_generation_first",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    let second = GeneratingChunks::new(
        "chunk_generation_second",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    for seed in 0..SEEDS {
        first.spawn(seed);
        second.spawn(seed);
    }
    // Proto chunk storage does not keep insertion order.
    let summary = |chunks: &GeneratingChunks| {
        let mut summary = chunks
            .entities()
            .iter()
            .map(|entity| format!("{} {:?}", entity.entity_type().key, entity.position()))
            .collect::<Vec<_>>();
        summary.sort();
        summary
    };
    assert!(!summary(&first).is_empty());
    assert_eq!(summary(&first), summary(&second));
}

#[test]
fn the_spawn_mobs_rule_and_unimplemented_types_place_nothing() {
    init();
    let plains = GeneratingChunks::new(
        "chunk_generation_no_spawn_mobs",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    assert!(
        plains
            .world()
            .set_game_rule(&vanilla_game_rules::SPAWN_MOBS, false)
    );
    for seed in 0..SEEDS {
        plains.spawn(seed);
    }
    assert!(plains.entities().is_empty());

    // Animals spawn on grass only.
    let stone = GeneratingChunks::new(
        "chunk_generation_stone",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::STONE.default_state(),
    );
    for seed in 0..SEEDS {
        stone.spawn(seed);
    }
    assert!(stone.entities().is_empty());

    // Desert creatures are rabbits and camels, both on sand.
    let desert = GeneratingChunks::new(
        "chunk_generation_desert",
        &vanilla_biomes::DESERT,
        vanilla_blocks::SAND.default_state(),
    );
    for seed in 0..SEEDS {
        desert.spawn(seed);
    }
    assert!(desert.entities().iter().all(|mob| {
        mob.entity_type() == &vanilla_entities::RABBIT
            || mob.entity_type() == &vanilla_entities::CAMEL
    }));
}

#[test]
fn peaceful_still_places_creatures() {
    init();
    let chunks = GeneratingChunks::new(
        "chunk_generation_peaceful",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    chunks.world().set_difficulty(Difficulty::Peaceful);
    for seed in 0..SEEDS {
        chunks.spawn(seed);
    }
    assert!(!chunks.entities().is_empty());
}

#[test]
fn top_non_colliding_positions_search_below_a_ceiling() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "chunk_generation_ceiling",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    insert_ready_full_chunk(world, CENTER);
    let place = |y: i32, state: BlockStateId| {
        assert!(world.set_block(BlockPos::new(3, y, 3), state, UpdateFlags::UPDATE_CLIENTS));
    };
    place(10, vanilla_blocks::LAVA.default_state());
    place(100, vanilla_blocks::NETHERRACK.default_state());

    // From the roof, down through the air to the lava.
    assert_eq!(
        NaturalSpawner::get_top_non_colliding_pos(world, &vanilla_entities::STRIDER, 3, 3),
        BlockPos::new(3, 10, 3)
    );

    let overworld = GeneratingChunks::new(
        "chunk_generation_no_ceiling",
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    insert_ready_full_chunk(overworld.world(), ChunkPos::new(4, 4));
    assert!(overworld.world().set_block(
        BlockPos::new(70, 20, 70),
        vanilla_blocks::GRASS_BLOCK.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    assert_eq!(
        NaturalSpawner::get_top_non_colliding_pos(
            overworld.world(),
            &vanilla_entities::COW,
            70,
            70
        ),
        BlockPos::new(70, 21, 70)
    );
}

#[test]
fn foxes_placed_by_chunk_generation_do_not_hunt_until_loaded() {
    init();
    let taiga = GeneratingChunks::new(
        "chunk_generation_taiga_foxes",
        &vanilla_biomes::TAIGA,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    );
    let mut foxes = 0;
    for seed in 0..SEEDS {
        taiga.spawn(seed);
    }
    for entity in taiga.entities() {
        let Some(mob) = entity
            .as_mob()
            .filter(|mob| mob.entity_type() == &vanilla_entities::FOX)
        else {
            continue;
        };
        foxes += 1;
        // Vanilla `Fox.finalizeSpawn` only sets prey goals on a `ServerLevel`.
        assert_eq!(
            mob.mob_base()
                .target_selector()
                .lock()
                .available_goal_count(),
            1
        );
    }
    assert!(foxes > 0, "foxes spawn with the taiga's chunks");
}
