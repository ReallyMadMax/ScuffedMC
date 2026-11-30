use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::SculkCatalystBlockEntity;
use crate::behavior::blocks::ChargeCursor;
use crate::block_entity::BlockEntity as _;
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{EndermiteEntity, ExperienceOrbEntity};
use crate::entity::{LivingEntity as _, next_entity_id};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const FLOOR_Y: i32 = 64;
const CATALYST_POS: BlockPos = BlockPos::new(8, FLOOR_Y, 6);
/// Endermite `xpReward`.
const ENDERMITE_EXPERIENCE: i32 = 3;
/// Ticks the endermite remembers being hurt by a player, so it drops experience.
const PLAYER_HURT_MEMORY_TICKS: i32 = 100;

/// A stone floor with a sculk catalyst in it.
fn catalyst_world(name: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(CATALYST_POS));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            ));
        }
    }
    assert!(world.set_block(
        CATALYST_POS,
        vanilla_blocks::SCULK_CATALYST.default_state(),
        UpdateFlags::UPDATE_NONE,
    ));
    fixture
}

/// Kills an endermite standing on the floor at `(x, z)` after a player hurt it.
fn kill_endermite(world: &Arc<World>, x: f64, z: f64) {
    let endermite = EndermiteEntity::new(
        &vanilla_entities::ENDERMITE,
        next_entity_id(),
        DVec3::new(x, f64::from(FLOOR_Y + 1), z),
        Arc::downgrade(world),
    );
    endermite.set_last_hurt_by_player_memory_time(PLAYER_HURT_MEMORY_TICKS);
    endermite.die(&DamageSource::environment(&vanilla_damage_types::GENERIC));
}

fn experience_near(world: &World, x: f64, z: f64) -> i32 {
    let y = f64::from(FLOOR_Y + 1);
    world
        .get_entities_in_aabb(&WorldAabb::new(
            x - 2.0,
            y - 2.0,
            z - 2.0,
            x + 2.0,
            y + 2.0,
            z + 2.0,
        ))
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ExperienceOrbEntity>())
        .map(|orb| orb.value() * orb.count())
        .sum()
}

fn with_catalyst<R>(world: &World, f: impl FnOnce(&SculkCatalystBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(CATALYST_POS) else {
        panic!("sculk catalyst has its block entity");
    };
    let Some(catalyst) = block_entity.downcast_ref::<SculkCatalystBlockEntity>() else {
        panic!("sculk catalyst block entity has the catalyst type");
    };
    f(catalyst)
}

#[test]
fn nearby_death_turns_experience_into_charge_that_spreads_sculk() {
    let fixture = catalyst_world("sculk_catalyst_death");
    let world = &fixture.world;

    // Out of the catalyst's eight-block reach the experience drops as usual.
    kill_endermite(world, 8.5, 15.5);
    assert_eq!(experience_near(world, 8.5, 15.5), ENDERMITE_EXPERIENCE);

    kill_endermite(world, 8.5, 8.5);
    assert_eq!(experience_near(world, 8.5, 8.5), 0);
    let charge_start = BlockPos::new(8, FLOOR_Y + 1, 8);
    with_catalyst(world, |catalyst| {
        assert_eq!(
            catalyst.listener().sculk_spreader().lock().cursors(),
            [ChargeCursor::new(charge_start, ENDERMITE_EXPERIENCE)]
        );
    });
    let blooming = world.get_block_state(CATALYST_POS);
    assert!(blooming.get_value(&BlockStateProperties::BLOOM));
    assert!(world.has_scheduled_block_tick(CATALYST_POS, &vanilla_blocks::SCULK_CATALYST));

    // The charge grows a vein over the floor, which turns the stone it covers into
    // sculk and spends one charge doing so.
    with_catalyst(world, |catalyst| catalyst.tick(world));
    assert_eq!(
        world.get_block_state(charge_start.below()).get_block(),
        &vanilla_blocks::SCULK
    );
    with_catalyst(world, |catalyst| {
        let spreader = catalyst.listener().sculk_spreader().lock();
        let charge: i32 = spreader.cursors().iter().map(ChargeCursor::charge).sum();
        assert_eq!(charge, ENDERMITE_EXPERIENCE - 1);
    });
}
