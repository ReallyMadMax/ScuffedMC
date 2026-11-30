//! The snow trail, and melting where it is too hot.

use std::sync::Arc;

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_dimension_types};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::{FLOOR_Y, field, field_in, init, lay_floor, on_floor, spawn_golem, tick};
use crate::entity::{Entity, LivingEntity};
use crate::test_support::{fresh_test_world_with_dimension_type, insert_ready_full_chunk};
use crate::world::World;

/// Vanilla `SnowGolem.aiStep` melting damage.
const MELT_DAMAGE: f32 = 1.0;

/// The four blocks around a golem standing on the corner where blocks 7 and 8 meet.
fn corner_blocks() -> [BlockPos; 4] {
    let y = FLOOR_Y + 1;
    [
        BlockPos::new(7, y, 7),
        BlockPos::new(8, y, 7),
        BlockPos::new(7, y, 8),
        BlockPos::new(8, y, 8),
    ]
}

fn is_block(world: &World, pos: BlockPos, block: BlockRef) -> bool {
    world.get_block_state(pos).get_block().key == block.key
}

#[test]
fn leaves_snow_on_the_four_blocks_around_its_feet() {
    let fixture = field("snow_golem_trail");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.0, 8.0));

    tick(world, &golem);

    for pos in corner_blocks() {
        assert!(
            is_block(world, pos, &vanilla_blocks::SNOW),
            "snow at {pos:?}"
        );
    }
    assert_eq!(
        golem.get_health(),
        golem.get_max_health(),
        "plains are cool enough"
    );
}

#[test]
fn snow_needs_air_and_a_floor_that_holds_it() {
    let fixture = field("snow_golem_trail_needs_floor");
    let world = &fixture.world;
    // The trail is laid in this order; the last block is checked by no later update.
    let [over_glass, _, occupied, over_air] = corner_blocks();
    assert!(world.set_block(
        occupied,
        vanilla_blocks::COBBLESTONE.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    assert!(world.set_block(
        over_air.below(),
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    assert!(world.set_block(
        over_glass.below(),
        vanilla_blocks::BARRIER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let golem = spawn_golem(world, on_floor(8.0, 8.0));

    tick(world, &golem);

    assert!(is_block(world, occupied, &vanilla_blocks::COBBLESTONE));
    assert!(world.get_block_state(over_air).is_air());
    assert!(
        world.get_block_state(over_glass).is_air(),
        "barriers cannot hold snow"
    );
}

#[test]
fn leaves_no_snow_without_mob_griefing() {
    let fixture = field("snow_golem_trail_no_griefing");
    let world = &fixture.world;
    assert!(world.set_game_rule(&MOB_GRIEFING, false));
    let golem = spawn_golem(world, on_floor(8.0, 8.0));

    tick(world, &golem);

    for pos in corner_blocks() {
        assert!(world.get_block_state(pos).is_air(), "at {pos:?}");
    }
}

#[test]
fn melts_in_a_hot_biome_yet_still_leaves_snow() {
    let fixture = field_in("snow_golem_melts_desert", &vanilla_biomes::DESERT);
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.0, 8.0));

    tick(world, &golem);

    assert_eq!(golem.get_health(), golem.get_max_health() - MELT_DAMAGE);
    for pos in corner_blocks() {
        assert!(
            is_block(world, pos, &vanilla_blocks::SNOW),
            "vanilla checks no temperature for the trail"
        );
    }
}

#[test]
fn melts_in_any_nether_biome() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "test",
        "snow_golem_melts_nether",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    lay_floor(world);
    let golem = spawn_golem(world, on_floor(8.0, 8.0));
    assert!(
        world
            .noise_biome_at_position(golem.position())
            .is_some_and(|biome| biome.snow_golem_melts.is_none()),
        "the biome itself says nothing"
    );

    tick(world, &golem);

    assert_eq!(golem.get_health(), golem.get_max_health() - MELT_DAMAGE);
}

#[test]
fn water_hurts_it() {
    let fixture = field("snow_golem_water");
    let world: &Arc<World> = &fixture.world;
    let feet = on_floor(8.5, 8.5);
    assert!(world.set_block(
        BlockPos::containing(feet.x, feet.y, feet.z),
        vanilla_blocks::WATER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let golem = spawn_golem(world, feet);

    tick(world, &golem);

    assert!(golem.get_health() < golem.get_max_health());
}
