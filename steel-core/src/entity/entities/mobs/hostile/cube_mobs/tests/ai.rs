//! Hopping, turning, chasing and floating.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_attributes, vanilla_blocks, vanilla_entities};
use steel_utils::BlockPos;
use steel_utils::types::UpdateFlags;

use super::{FLOOR_Y, field, on_floor, spawn_magma_cube, spawn_slime, tick, tick_until};
use crate::entity::ai::control::CubeMobMoveControl;
use crate::entity::entities::IronGolemEntity;
use crate::entity::{AbstractCubeMob, Entity, LivingEntity, Mob, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::TestPlayerBuilder;
use crate::world::World;

/// More control ticks than the longest wait between two hops.
const MAX_HOP_GAP: usize = 200;
/// Ticks for a cube to notice a player and hop over to it.
const CHASE_TICKS: usize = 400;
/// Ticks for a sunk cube to bob up to the surface.
const FLOAT_TICKS: usize = 200;

/// Runs grounded control ticks on `cube`, wanting to move each tick, and returns how many
/// ticks pass from one hop to the next.
fn hop_gap(cube: &dyn AbstractCubeMob) -> usize {
    let tick_and_hop = || {
        cube.set_on_ground(true);
        cube.mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_movement(1.0);
        CubeMobMoveControl::tick(cube);
        cube.mob_base().controls().lock().jump_control.tick()
    };
    assert!(
        (0..MAX_HOP_GAP).any(|_| tick_and_hop()),
        "the cube hops at all"
    );
    (1..=MAX_HOP_GAP)
        .find(|_| tick_and_hop())
        .unwrap_or_else(|| panic!("no second hop within {MAX_HOP_GAP} ticks"))
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn cubes_wait_between_hops_magma_cubes_longer_and_aggressive_cubes_less() {
    let fixture = field("cube_mob_hop_gaps");
    let world = &fixture.world;
    for _ in 0..8 {
        let slime = spawn_slime(world, on_floor(0.5, 0.5), 2);
        assert!(
            (11..=30).contains(&hop_gap(slime.as_ref())),
            "a slime waits 10 to 29 ticks"
        );

        let angry = spawn_slime(world, on_floor(2.5, 0.5), 2);
        angry
            .cube_mob_base()
            .move_control()
            .lock()
            .set_direction(0.0, true);
        assert!(
            (4..=10).contains(&hop_gap(angry.as_ref())),
            "an aggressive slime waits a third as long"
        );

        let magma_cube = spawn_magma_cube(world, on_floor(4.5, 0.5), 2);
        assert!(
            (41..=117).contains(&hop_gap(magma_cube.as_ref())),
            "a magma cube waits four times as long"
        );
    }
}

#[test]
fn cubes_turn_at_most_ninety_degrees_a_tick_and_only_move_on_hops() {
    let fixture = field("cube_mob_turning");
    let world = &fixture.world;
    let slime = spawn_slime(world, on_floor(0.5, 0.5), 2);
    slime
        .cube_mob_base()
        .move_control()
        .lock()
        .set_direction(135.0, false);
    slime.set_on_ground(true);

    CubeMobMoveControl::tick(slime.as_ref());
    assert_eq!(slime.rotation().0, 90.0);
    assert_eq!(slime.y_body_rot(), 90.0);
    assert_eq!(slime.travel_input().forward(), 0.0, "no movement wanted");
    CubeMobMoveControl::tick(slime.as_ref());
    assert_eq!(slime.rotation().0, 135.0);

    let speed = slime
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
    slime
        .mob_base()
        .controls()
        .lock()
        .move_control
        .set_wanted_movement(1.0);
    CubeMobMoveControl::tick(slime.as_ref());
    assert_eq!(slime.get_speed(), speed, "hopping moves at full speed");
    slime
        .mob_base()
        .controls()
        .lock()
        .move_control
        .set_wanted_movement(1.0);
    CubeMobMoveControl::tick(slime.as_ref());
    assert_eq!(
        slime.get_speed(),
        0.0,
        "waiting for the next hop stands still"
    );
}

#[test]
fn slimes_chase_nearby_players_but_not_ones_far_above() {
    let fixture = field("cube_mob_chase");
    let world = &fixture.world;
    let slime = spawn_slime(world, on_floor(0.5, 0.5), 2);
    let player = spawn_player(world, "Prey", on_floor(8.5, 0.5));
    let start = slime.position().distance(player.position());
    assert!(
        tick_until(world, &slime, CHASE_TICKS, || {
            slime.position().distance(player.position()) < start / 2.0
        }),
        "the slime hops over to the player"
    );
    assert!(
        slime
            .target()
            .is_some_and(|target| target.id() == player.id())
    );

    let high_fixture = field("cube_mob_chase_high");
    let high_world = &high_fixture.world;
    // High enough that even a hopping slime is more than four blocks below.
    let pillar = BlockPos::new(8, FLOOR_Y + 8, 0);
    assert!(high_world.set_block(
        pillar,
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    let watcher = spawn_slime(high_world, on_floor(0.5, 0.5), 2);
    let high_player = spawn_player(
        high_world,
        "Perched",
        DVec3::new(8.5, f64::from(pillar.y() + 1), 0.5),
    );
    for _ in 0..CHASE_TICKS / 4 {
        tick(high_world, &watcher);
    }
    assert!(
        watcher.target().is_none(),
        "players more than four blocks up are ignored"
    );
    assert_eq!(high_player.get_health(), high_player.get_max_health());
}

#[test]
fn cubes_go_after_iron_golems_too() {
    let fixture = field("cube_mob_chase_golem");
    let world = &fixture.world;
    let magma_cube = spawn_magma_cube(world, on_floor(0.5, 0.5), 2);
    let golem = Arc::new(IronGolemEntity::new(
        &vanilla_entities::IRON_GOLEM,
        next_entity_id(),
        on_floor(6.5, 0.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<IronGolemEntity>::clone(&golem))
        .expect("the golem attaches to the loaded chunk");
    assert!(tick_until(world, &magma_cube, CHASE_TICKS, || {
        magma_cube
            .target()
            .is_some_and(|target| target.id() == golem.id())
    }));
}

#[test]
fn sunk_cubes_bob_up_to_the_surface() {
    let fixture = field("cube_mob_float");
    let world = &fixture.world;
    let surface_y = FLOOR_Y + 4;
    for x in -2..=2 {
        for z in -2..=2 {
            for y in FLOOR_Y + 1..=surface_y {
                assert!(world.set_block(
                    BlockPos::new(x, y, z),
                    vanilla_blocks::WATER.default_state(),
                    UpdateFlags::UPDATE_CLIENTS
                ));
            }
        }
    }
    let slime = spawn_slime(world, on_floor(0.5, 0.5), 1);
    assert!(
        tick_until(world, &slime, FLOAT_TICKS, || {
            slime.position().y > f64::from(surface_y - 1)
        }),
        "the slime floats up instead of staying on the bottom"
    );
}
