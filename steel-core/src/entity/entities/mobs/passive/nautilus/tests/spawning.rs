//! The spawn rule, drying out on land, and dolphins escorting ridden nautiluses.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::{BlockPos, ChunkPos};

use super::{
    FLOOR_Y, IN_WATER, WATER_TOP_Y, hold, interact, nautilus, sea, set, shared, spawn_player,
    tame_nautilus, tick, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{FollowPlayerRiddenEntityGoal, Goal as _};
use crate::entity::entities::DolphinEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, RiderMove, SpawnPlacements, next_entity_id,
};
use crate::test_support::{fresh_test_world, insert_ready_full_chunk, legacy_random};
use crate::world::LevelReader as _;

/// Vanilla `checkNautilusSpawnRules`: from 25 to 5 blocks below sea level.
const MAX_DEPTH: i32 = 25;
const MIN_DEPTH: i32 = 5;
/// Vanilla `getMaxAirSupply` for nautiluses, and `handleAirSupply`'s dry-out threshold.
const MAX_AIR_SUPPLY: i32 = 300;
const DRY_OUT_AIR: i32 = -20;

#[test]
fn nautiluses_spawn_in_water_between_five_and_twenty_five_blocks_below_sea_level() {
    let fixture = sea("nautilus_spawn_rule");
    let world = &fixture.world;
    let sea_level = world.sea_level();
    let spawns = |y: i32| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::NAUTILUS,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(8, y, 8),
            &mut legacy_random(0),
        )
    };
    for y in FLOOR_Y + 1..=sea_level {
        let pos = BlockPos::new(8, y, 8);
        let expected = y >= sea_level - MAX_DEPTH
            && y <= sea_level - MIN_DEPTH
            && world.get_block_state(pos.below()).get_block() == &vanilla_blocks::WATER
            && world.get_block_state(pos.above()).get_block() == &vanilla_blocks::WATER;
        assert_eq!(spawns(y), expected, "y = {y}");
    }
    assert!(
        (FLOOR_Y + 1..=WATER_TOP_Y).any(spawns),
        "the test sea has room to spawn"
    );
}

#[test]
fn out_of_water_it_dries_out() {
    super::init();
    let fixture = fresh_test_world("nautilus_dries_out");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
        }
    }
    let nautilus = nautilus(world, DVec3::new(8.5, f64::from(FLOOR_Y + 1), 8.5));
    assert_eq!(nautilus.air_supply(), MAX_AIR_SUPPLY);
    let health = nautilus.get_health();
    let entity = shared(&nautilus);
    let ticks = usize::try_from(MAX_AIR_SUPPLY - DRY_OUT_AIR + 2).expect("fits");

    let hurt = tick_until(world, &[&entity], ticks, || nautilus.get_health() < health);

    assert!(hurt, "it dried out");
    assert!((health - nautilus.get_health() - 2.0).abs() < f32::EPSILON);
}

#[test]
fn in_water_its_air_stays_full() {
    let fixture = sea("nautilus_air_in_water");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    nautilus.set_air_supply(10);
    let entity = shared(&nautilus);

    tick(world, &[&entity]);

    assert_eq!(nautilus.air_supply(), MAX_AIR_SUPPLY);
}

#[test]
fn dolphins_follow_a_nautilus_a_moving_player_rides() {
    let fixture = sea("nautilus_dolphin_escort");
    let world = &fixture.world;
    let player = spawn_player(world, "Escorted", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    let dolphin = Arc::new(DolphinEntity::new(
        &vanilla_entities::DOLPHIN,
        next_entity_id(),
        IN_WATER + DVec3::new(3.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<DolphinEntity>::clone(&dolphin))
        .expect("the dolphin attaches to the loaded chunk");
    let mut goal =
        FollowPlayerRiddenEntityGoal::new(|entity| entity.as_abstract_nautilus().is_some());
    player.base().compute_known_speed();
    player.base().compute_known_speed();
    assert!(!goal.can_use(dolphin.as_ref()), "the rider is still");

    let _ = nautilus.try_set_position(IN_WATER + DVec3::new(0.0, 0.0, 1.0));
    nautilus.position_rider(player.as_ref(), RiderMove::Snap);
    player.base().compute_known_speed();

    assert!(goal.can_use(dolphin.as_ref()), "the rider moved");
    goal.start(dolphin.as_ref());
    assert!(goal.can_continue_to_use(dolphin.as_ref()));
}
