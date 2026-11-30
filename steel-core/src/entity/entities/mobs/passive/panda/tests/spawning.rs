//! Panda spawning: the animal spawn rule, random genes and jungle spawns.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::MobCategory;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::random::RandomSource;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::super::PandaEntity;
use super::super::gene::Gene;
use super::{FLOOR_Y, init};
use crate::chunk::chunk_holder::TickingReadiness;
use crate::chunk::chunk_ticket_manager::ChunkTicketLevel;
use crate::entity::{Entity as _, EntitySpawnReason, SpawnPlacements, next_entity_id};
use crate::level_data::RespawnData;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk_with_biome,
    legacy_random,
};
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Spawn passes tried; pandas weigh 80 of the bamboo jungle's creature spawns.
const SEEDS: u64 = 256;
/// Odd multiplier spreading test seeds over the seed space.
const SEED_SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;
const START: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

/// Entity-ticking bamboo jungle chunks around chunk (0, 0), grass at [`FLOOR_Y`], a
/// player off to the side and the world spawn far away.
fn bamboo_jungle(key: &'static str) -> (TestWorld, Arc<Player>) {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -1..=1 {
        for chunk_z in -1..=1 {
            let pos = ChunkPos::new(chunk_x, chunk_z);
            let holder =
                insert_ready_full_chunk_with_biome(world, pos, &vanilla_biomes::BAMBOO_JUNGLE);
            holder.set_simulation_level(Some(ChunkTicketLevel::ENTITY_TICKING_CHUNK));
            holder.transition_ticking_readiness(TickingReadiness::EntityTicking);
            world.update_entity_chunk_visibility(pos, holder.entity_visibility());
            for x in 0..16 {
                for z in 0..16 {
                    let floor = BlockPos::new(chunk_x * 16 + x, FLOOR_Y, chunk_z * 16 + z);
                    assert!(world.set_block(
                        floor,
                        vanilla_blocks::GRASS_BLOCK.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }
    world.set_effective_respawn_data(RespawnData::of(
        world.key.clone(),
        BlockPos::new(10_000, 64, 10_000),
        0.0,
        0.0,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Explorer", next_entity_id()).build();
    player.restore_game_modes(GameType::Survival, None);
    assert!(player.try_set_position(DVec3::new(8.5, 64.0, 40.5)).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    (fixture, player)
}

fn check(world: &Arc<World>, pos: BlockPos) -> bool {
    SpawnPlacements::check_spawn_rules(
        &vanilla_entities::PANDA,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut legacy_random(0),
    )
}

#[test]
fn pandas_spawn_on_lit_animal_ground_only() {
    let (fixture, _player) = bamboo_jungle("panda_spawn_rule");
    let world = &fixture.world;
    assert!(check(world, START), "grass under open sky");

    let sand = BlockPos::new(12, FLOOR_Y, 12);
    assert!(world.set_block(
        sand,
        vanilla_blocks::SAND.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    assert!(!check(world, sand.above()), "sand is no animal ground");
}

#[test]
fn pandas_spawn_naturally_in_bamboo_jungles_with_rolled_genes() {
    let (fixture, _player) = bamboo_jungle("panda_natural_spawn");
    let world = &fixture.world;

    for seed in 0..SEEDS {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Creature,
            world,
            ChunkPos::new(0, 0),
            START,
            &mut Unconstrained,
            &mut RandomSource::Legacy(LegacyRandom::from_seed(seed.wrapping_mul(SEED_SPREAD))),
        );
    }

    let pandas: Vec<_> = world
        .entity_manager()
        .get_accessible_entities()
        .into_iter()
        .filter(|entity| entity.entity_type() == &vanilla_entities::PANDA)
        .collect();
    assert!(!pandas.is_empty(), "pandas spawned");
    let genes: Vec<_> = pandas
        .iter()
        .filter_map(|entity| entity.downcast_ref::<PandaEntity>())
        .map(|panda| (panda.main_gene(), panda.hidden_gene()))
        .collect();
    assert!(
        genes
            .iter()
            .any(|&(main, hidden)| main != Gene::Normal || hidden != Gene::Normal),
        "spawned pandas roll their genes"
    );
}
