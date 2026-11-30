//! Structure spawn overrides and nether fortress spawns.

use std::sync::Arc;

use glam::{DVec3, IVec3};
use steel_registry::entity_type::MobCategory;
use steel_registry::structure::TerrainAdjustment;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_dimension_types, vanilla_entities};
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, BoundingBox, ChunkPos, Identifier};
use steel_worldgen::structure::{StructurePiece, StructureStart};

use super::packs::{START, grass_world, mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, init, insert_entity_ticking_chunk};
use crate::chunk::status::ChunkStatus;
use crate::entity::SharedEntity;
use crate::test_support::fresh_test_world_with_dimension_type;
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

fn piece(min: IVec3, max: IVec3) -> StructurePiece {
    StructurePiece::non_jigsaw(
        Identifier::vanilla_static("test_piece"),
        BoundingBox::new(min, max),
        0,
        None,
    )
}

/// Adds a start of `structure` in `start_chunk` that `referencing` chunks point to.
fn add_structure(
    world: &World,
    structure: &'static str,
    start_chunk: ChunkPos,
    pieces: Vec<StructurePiece>,
    referencing: &[ChunkPos],
) {
    let id = Identifier::vanilla_static(structure);
    let holder = |pos: ChunkPos| {
        world
            .chunk_map
            .chunks
            .read_sync(&pos, |_, holder| Arc::clone(holder))
            .expect("the test chunk is loaded")
    };
    let start_holder = holder(start_chunk);
    let Some(chunk) = start_holder.try_chunk(ChunkStatus::StructureStarts) else {
        panic!("the start chunk has structure starts");
    };
    chunk.structure_starts_mut().insert(
        id.clone(),
        StructureStart::new(id.clone(), start_chunk, pieces, TerrainAdjustment::None),
    );
    for &pos in referencing {
        let referencing_holder = holder(pos);
        let Some(chunk) = referencing_holder.try_chunk(ChunkStatus::StructureReferences) else {
            panic!("the referencing chunk has structure references");
        };
        chunk
            .structure_references_mut()
            .entry(id.clone())
            .or_default()
            .insert(start_chunk);
    }
}

#[test]
fn piece_overrides_apply_inside_a_piece_only() {
    init();
    let fixture = grass_world("natural_spawner_trial_chamber_override");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    let biome_creatures = NaturalSpawner::mobs_at(world, MobCategory::Creature, START);
    assert!(!biome_creatures.is_empty());

    // Trial chambers override every category with no spawns inside their pieces.
    add_structure(
        world,
        "trial_chambers",
        ChunkPos::new(-1, 0),
        vec![
            piece(
                IVec3::new(-20, FLOOR_Y - 4, -20),
                IVec3::new(20, FLOOR_Y + 4, 20),
            ),
            piece(
                IVec3::new(-20, FLOOR_Y + 30, -20),
                IVec3::new(-10, FLOOR_Y + 40, -10),
            ),
        ],
        &[ChunkPos::new(0, 0)],
    );
    assert!(NaturalSpawner::mobs_at(world, MobCategory::Creature, START).is_empty());
    // Inside the start's box but outside its pieces, the biome applies.
    let between_pieces = START.above_n(20);
    assert!(
        NaturalSpawner::mobs_at(world, MobCategory::Creature, between_pieces)
            .contains(&biome_creatures.entries()[0].data)
    );

    for seed in 0..64 {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Creature,
            world,
            ChunkPos::new(0, 0),
            START,
            &mut Unconstrained,
            &mut random(seed),
        );
    }
    assert!(mobs_of(world, MobCategory::Creature).is_empty());
}

#[test]
fn full_overrides_cover_the_whole_start_box() {
    init();
    let fixture = grass_world("natural_spawner_outpost_override");
    let world = &fixture.world;
    add_structure(
        world,
        "pillager_outpost",
        ChunkPos::new(0, 0),
        vec![
            piece(IVec3::new(0, FLOOR_Y + 1, 0), IVec3::new(2, FLOOR_Y + 3, 2)),
            piece(
                IVec3::new(12, FLOOR_Y + 1, 12),
                IVec3::new(14, FLOOR_Y + 3, 14),
            ),
        ],
        &[ChunkPos::new(0, 0)],
    );

    let outpost = NaturalSpawner::mobs_at(world, MobCategory::Monster, START);
    assert_eq!(outpost.entries().len(), 1);
    assert_eq!(
        outpost.entries()[0].data.entity_type,
        &vanilla_entities::PILLAGER
    );
    // Other categories keep the biome's spawns.
    assert!(!NaturalSpawner::mobs_at(world, MobCategory::Creature, START).is_empty());
    // Above the start's box, the biome's monsters apply again.
    let above = NaturalSpawner::mobs_at(world, MobCategory::Monster, START.above_n(10));
    assert!(above.entries().len() > 1);
}

#[test]
fn nether_bricks_inside_a_fortress_offer_its_enemies() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "fortress",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            let pos = ChunkPos::new(x, z);
            insert_entity_ticking_chunk(world, pos, &vanilla_biomes::NETHER_WASTES);
            fill_floor(world, pos, vanilla_blocks::NETHER_BRICKS.default_state());
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    let wastes = NaturalSpawner::mobs_at(world, MobCategory::Monster, START);
    assert!(!NaturalSpawner::is_in_nether_fortress_bounds(
        START,
        world,
        MobCategory::Monster
    ));

    // One small piece away from the start, inside a box spanning the loaded chunks.
    add_structure(
        world,
        "fortress",
        ChunkPos::new(0, 0),
        vec![
            piece(
                IVec3::new(-16, FLOOR_Y - 8, -16),
                IVec3::new(-14, FLOOR_Y - 6, -14),
            ),
            piece(
                IVec3::new(30, FLOOR_Y + 10, 30),
                IVec3::new(31, FLOOR_Y + 12, 31),
            ),
        ],
        &[
            ChunkPos::new(-1, -1),
            ChunkPos::new(0, 0),
            ChunkPos::new(1, 1),
            ChunkPos::new(0, 1),
            ChunkPos::new(1, 0),
            ChunkPos::new(-1, 0),
            ChunkPos::new(0, -1),
            ChunkPos::new(-1, 1),
            ChunkPos::new(1, -1),
        ],
    );
    assert!(NaturalSpawner::is_in_nether_fortress_bounds(
        START,
        world,
        MobCategory::Monster
    ));
    assert!(!NaturalSpawner::is_in_nether_fortress_bounds(
        START,
        world,
        MobCategory::Creature
    ));
    let enemies = NaturalSpawner::mobs_at(world, MobCategory::Monster, START);
    assert!(
        enemies
            .entries()
            .iter()
            .any(|entry| entry.data.entity_type == &vanilla_entities::BLAZE)
    );

    // Off nether bricks the fortress' own override needs a piece, which is not here.
    let netherrack = START.offset(4, 0, 0);
    assert!(world.set_block(
        netherrack.below(),
        vanilla_blocks::NETHERRACK.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    let off_bricks = NaturalSpawner::mobs_at(world, MobCategory::Monster, netherrack);
    assert_eq!(off_bricks.entries().len(), wastes.entries().len());
    assert!(
        off_bricks
            .entries()
            .iter()
            .all(|entry| entry.data.entity_type != &vanilla_entities::BLAZE)
    );

    for seed in 0..64 {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Monster,
            world,
            ChunkPos::new(0, 0),
            START,
            &mut Unconstrained,
            &mut random(seed),
        );
    }
    let monsters = mobs_of(world, MobCategory::Monster);
    assert!(
        monsters
            .iter()
            .any(|mob| mob.entity_type() == &vanilla_entities::BLAZE),
        "fortress packs spawn blazes"
    );
    assert!(monsters.iter().all(is_fortress_mob));
}

#[test]
fn only_the_referenced_structure_start_counts() {
    init();
    let fixture = grass_world("natural_spawner_shared_start_chunk");
    let world = &fixture.world;
    // The start chunk also holds other structures' starts whose pieces cover the spot;
    // only the trial chambers are referenced here, and their piece is elsewhere.
    for structure in ["pillager_outpost", "swamp_hut", "monument", "ancient_city"] {
        add_structure(
            world,
            structure,
            ChunkPos::new(-1, 0),
            vec![piece(
                IVec3::new(0, FLOOR_Y, 0),
                IVec3::new(15, FLOOR_Y + 4, 15),
            )],
            &[],
        );
    }
    add_structure(
        world,
        "trial_chambers",
        ChunkPos::new(-1, 0),
        vec![piece(IVec3::new(-30, 0, -30), IVec3::new(-20, 4, -20))],
        &[ChunkPos::new(0, 0)],
    );
    assert!(!NaturalSpawner::mobs_at(world, MobCategory::Creature, START).is_empty());
}

/// Vanilla's fortress enemies.
fn is_fortress_mob(mob: &SharedEntity) -> bool {
    [
        &vanilla_entities::BLAZE,
        &vanilla_entities::MAGMA_CUBE,
        &vanilla_entities::SKELETON,
        &vanilla_entities::WITHER_SKELETON,
        &vanilla_entities::ZOMBIFIED_PIGLIN,
    ]
    .contains(&mob.entity_type())
}
