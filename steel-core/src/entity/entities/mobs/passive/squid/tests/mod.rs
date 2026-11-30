mod glow_squid;

use steel_registry::{init_vanilla_registry, vanilla_entities};

use super::*;

fn test_squid() -> SquidEntity {
    init_vanilla_registry();
    SquidEntity::new(&vanilla_entities::SQUID, 1, DVec3::ZERO, Weak::new())
}

/// A nose-down squid inks behind itself, so Z comes out positive. Reaching for
/// `DVec3::rotate_x` mirrors it and the ink squirts forwards instead.
#[test]
fn rotate_vector_trails_ink_behind_a_pitched_squid() {
    let squid = test_squid();
    squid.squid_base.state.lock().x_body_rot_old = 30.0;

    let rotated = squid.rotate_vector(DVec3::new(0.0, -1.0, 0.0));

    assert!(
        (rotated - DVec3::new(0.0, -0.866_025, 0.5)).length() < 1e-4,
        "ink must trail behind the squid, got {rotated:?}"
    );
}

/// A squid in water pushes off along its movement vector late in each tentacle stroke.
#[test]
fn a_squid_in_water_swims_along_its_movement_vector() {
    use std::sync::Arc;

    use steel_registry::vanilla_blocks;
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};

    use crate::behavior::init_behaviors;
    use crate::entity::{init_entities, next_entity_id};
    use crate::test_support::{
        advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
    };

    /// Ticks covering several tentacle strokes at the slowest tentacle speed.
    const STROKE_TICKS: usize = 200;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("squid_swims");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            for y in 40..=62 {
                assert!(world.set_block(
                    BlockPos::new(x, y, z),
                    vanilla_blocks::WATER.default_state(),
                    UpdateFlags::UPDATE_ALL
                ));
            }
        }
    }
    let squid = Arc::new(SquidEntity::new(
        &vanilla_entities::SQUID,
        next_entity_id(),
        DVec3::new(8.5, 50.0, 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SquidEntity>::clone(&squid))
        .expect("the squid attaches to the loaded chunk");
    squid.set_no_ai(true);
    let push = DVec3::new(0.02, 0.0, 0.0);

    let mut pushed = false;
    for _ in 0..STROKE_TICKS {
        squid.set_movement_vector(push);
        advance_test_game_time_to(world, world.game_time() + 1);
        Arc::<SquidEntity>::clone(&squid).tick();
        if squid.velocity().x > 0.0 {
            pushed = true;
            break;
        }
    }

    assert!(
        pushed,
        "the stroke sets the squid's velocity to its movement vector"
    );
}
