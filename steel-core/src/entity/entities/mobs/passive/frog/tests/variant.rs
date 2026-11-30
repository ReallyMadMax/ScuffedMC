//! Frog variants: biome selection and persistence.

use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::biome::BiomeRef;
use steel_registry::{
    init_vanilla_registry, vanilla_biomes, vanilla_entities, vanilla_frog_variants,
};
use steel_utils::ChunkPos;

use super::super::FrogEntity;
use crate::behavior::init_behaviors;
use crate::entity::{Entity, EntitySpawnReason, Mob, next_entity_id};
use crate::test_support::{fresh_test_world, insert_ready_full_chunk_with_biome};

fn frog_spawned_in(key: &'static str, biome: BiomeRef) -> FrogEntity {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk_with_biome(world, ChunkPos::new(0, 0), biome);
    let frog = FrogEntity::new(
        &vanilla_entities::FROG,
        next_entity_id(),
        DVec3::new(8.5, 64.0, 8.5),
        Arc::downgrade(world),
    );
    let difficulty = world.get_current_difficulty_at(frog.block_position());
    let _ = frog.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    frog
}

#[test]
fn frogs_take_the_variant_of_the_biome_they_spawn_in() {
    for (key, biome, variant) in [
        (
            "frog_variant_desert",
            &vanilla_biomes::DESERT,
            &vanilla_frog_variants::WARM,
        ),
        (
            "frog_variant_snowy",
            &vanilla_biomes::SNOWY_PLAINS,
            &vanilla_frog_variants::COLD,
        ),
        (
            "frog_variant_plains",
            &vanilla_biomes::PLAINS,
            &vanilla_frog_variants::TEMPERATE,
        ),
    ] {
        let frog = frog_spawned_in(key, biome);
        assert_eq!(frog.variant().key, variant.key, "in {}", biome.key);
    }
}

#[test]
fn the_variant_survives_saving_and_loading() {
    init_vanilla_registry();
    let frog = FrogEntity::new(
        &vanilla_entities::FROG,
        next_entity_id(),
        DVec3::ZERO,
        Weak::new(),
    );
    frog.set_variant(&vanilla_frog_variants::COLD);
    let mut nbt = NbtCompound::new();
    frog.save_additional(&mut nbt);
    assert_eq!(
        nbt.string("variant").map(ToString::to_string),
        Some("minecraft:cold".to_owned())
    );
    assert_eq!(nbt.int("Age"), None, "frogs have no baby stage to save");

    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    let loaded = FrogEntity::new(
        &vanilla_entities::FROG,
        next_entity_id(),
        DVec3::ZERO,
        Weak::new(),
    );
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.variant().key, vanilla_frog_variants::COLD.key);
}
