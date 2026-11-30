use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_attributes, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::StriderEntity;
use crate::bootstrap::init_globals;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, PathfinderMob as _, next_entity_id,
};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk, legacy_random};
use crate::world::World;

const STRIDER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
const BASE_SPEED: f64 = 0.175;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn strider(world: &Arc<World>) -> Arc<StriderEntity> {
    let strider = Arc::new(StriderEntity::new(
        &vanilla_entities::STRIDER,
        next_entity_id(),
        STRIDER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<StriderEntity>::clone(&strider))
        .expect("strider should attach to the loaded chunk");
    strider
}

fn speed(strider: &StriderEntity) -> f64 {
    strider
        .attributes()
        .lock()
        .get_value(vanilla_attributes::MOVEMENT_SPEED)
        .unwrap_or_default()
}

#[test]
fn a_strider_away_from_warmth_shivers_and_slows() {
    let fixture = world("strider_cold");
    let world = &fixture.world;
    let strider = strider(world);

    Arc::<StriderEntity>::clone(&strider).tick();

    assert!(strider.is_suffocating());
    assert!(speed(&strider) < BASE_SPEED);
}

#[test]
fn a_strider_standing_on_lava_stays_warm() {
    let fixture = world("strider_warm");
    let world = &fixture.world;
    assert!(world.set_block(
        BlockPos::new(8, FLOOR_Y, 8),
        vanilla_blocks::LAVA.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let strider = strider(world);
    strider.set_suffocating(true);

    Arc::<StriderEntity>::clone(&strider).tick();

    assert!(!strider.is_suffocating());
    assert!((speed(&strider) - BASE_SPEED).abs() < 1.0e-6);
}

#[test]
fn striders_walk_on_lava_and_prefer_it() {
    let fixture = world("strider_lava");
    let world = &fixture.world;
    let lava = BlockPos::new(4, FLOOR_Y, 4);
    assert!(world.set_block(
        lava,
        vanilla_blocks::LAVA.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let strider = strider(world);

    assert!(strider.get_walk_target_value_in(lava, world.as_ref()) > 0.0);
    assert!(strider.is_stable_destination(lava));
    assert!(!strider.is_on_fire());
    assert!(strider.is_sensitive_to_water());
}

#[test]
fn the_spawn_rule_needs_air_above_a_lava_column() {
    let fixture = world("strider_spawn_rule");
    let world = &fixture.world;
    for y in 64..=66 {
        assert!(world.set_block(
            BlockPos::new(2, y, 2),
            vanilla_blocks::LAVA.default_state(),
            UpdateFlags::UPDATE_ALL,
        ));
    }
    let mut random = legacy_random(1);
    let rule = StriderEntity::SPAWN_RULE;
    assert!(rule(
        &vanilla_entities::STRIDER,
        world,
        EntitySpawnReason::Natural,
        BlockPos::new(2, 64, 2),
        &mut random,
    ));
    assert!(world.set_block(
        BlockPos::new(2, 67, 2),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    assert!(!rule(
        &vanilla_entities::STRIDER,
        world,
        EntitySpawnReason::Natural,
        BlockPos::new(2, 64, 2),
        &mut random,
    ));
}

#[test]
fn finalized_adults_spawn_with_plain_or_jockey_group_data() {
    let fixture = world("strider_finalize");
    let world = &fixture.world;
    let strider = strider(world);
    let difficulty = world.get_current_difficulty_at(strider.block_position());
    let group = strider.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(group.is_some());
}
