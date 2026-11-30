//! Magma cubes shrugging off fire and lava, and jumping through it.

use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{vanilla_blocks, vanilla_damage_types};
use steel_utils::BlockPos;
use steel_utils::types::UpdateFlags;

use super::{FLOOR_Y, field, on_floor, spawn_magma_cube, spawn_slime, tick};
use crate::entity::damage::DamageSource;
use crate::entity::{Entity, LivingEntity};

/// Ticks a cube spends in lava; lava hurts every tick it is not immune.
const LAVA_TICKS: usize = 10;

#[test]
fn magma_cubes_are_not_hurt_by_lava_or_fire_but_slimes_are() {
    let fixture = field("cube_mob_lava");
    let world = &fixture.world;
    for x in [0, 4] {
        assert!(world.set_block(
            BlockPos::new(x, FLOOR_Y + 1, 0),
            vanilla_blocks::LAVA.default_state(),
            UpdateFlags::UPDATE_CLIENTS
        ));
    }
    let magma_cube = spawn_magma_cube(world, on_floor(0.5, 0.5), 2);
    let slime = spawn_slime(world, on_floor(4.5, 0.5), 2);

    for _ in 0..LAVA_TICKS {
        tick(world, &magma_cube);
        tick(world, &slime);
    }

    assert_eq!(
        magma_cube.get_health(),
        4.0,
        "lava does not hurt magma cubes"
    );
    assert!(slime.get_health() < 4.0, "lava burns slimes");
    assert!(
        !magma_cube.hurt(
            world,
            &DamageSource::environment(&vanilla_damage_types::IN_FIRE),
            1.0
        ),
        "fire does not hurt magma cubes"
    );
    magma_cube.set_remaining_fire_ticks(100);
    assert!(!magma_cube.is_on_fire(), "magma cubes never look burning");
}

#[test]
fn magma_cubes_jump_higher_by_size_and_shoot_up_lava() {
    let fixture = field("cube_mob_magma_jump");
    let world = &fixture.world;
    let magma_cube = spawn_magma_cube(world, on_floor(0.5, 0.5), 4);
    let slime = spawn_slime(world, on_floor(4.5, 0.5), 4);

    magma_cube.jump_from_ground();
    slime.jump_from_ground();
    assert_eq!(
        magma_cube.velocity().y,
        f64::from(slime.get_jump_power() + 4.0 * 0.1_f32),
        "a magma cube adds a tenth of its size"
    );
    assert_eq!(slime.velocity().y, f64::from(slime.get_jump_power()));

    magma_cube.set_velocity(glam::DVec3::ZERO);
    magma_cube.jump_in_liquid(&FluidTag::LAVA);
    assert_eq!(
        magma_cube.velocity().y,
        f64::from(0.22_f32 + 4.0 * 0.05_f32)
    );
    magma_cube.jump_in_liquid(&FluidTag::WATER);
    assert_eq!(
        magma_cube.velocity().y,
        f64::from(0.22_f32 + 4.0 * 0.05_f32) + f64::from(0.04_f32),
        "water jumps are the usual nudge"
    );
}
