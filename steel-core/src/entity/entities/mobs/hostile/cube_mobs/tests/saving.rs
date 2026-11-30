//! Saving and loading a cube's size.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_attributes, vanilla_entities};

use super::super::{MagmaCubeEntity, SlimeEntity};
use super::{field, on_floor, spawn_magma_cube, spawn_slime, tick_until};
use crate::entity::{AbstractCubeMob, Entity, LivingEntity};
use crate::world::World;

/// Long enough for a dropped cube to land.
const LANDING_TICKS: usize = 40;

fn save(cube: &dyn Entity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    if let Some(living) = cube.as_living_entity() {
        living.save_persistent_living_data(&mut nbt);
    }
    cube.save_additional(&mut nbt);
    nbt
}

fn load(loaded: &dyn Entity, nbt: &NbtCompound) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    if let Some(living) = loaded.as_living_entity() {
        living.load_persistent_living_data((&borrowed).into());
    }
    loaded.load_additional((&borrowed).into());
}

fn fresh_slime(world: &Arc<World>) -> SlimeEntity {
    SlimeEntity::new(
        &vanilla_entities::SLIME,
        2,
        DVec3::ZERO,
        Arc::downgrade(world),
    )
}

#[test]
fn size_and_ground_contact_survive_saving() {
    let fixture = field("cube_mob_saving");
    let world = &fixture.world;
    let slime = spawn_slime(world, on_floor(0.5, 0.5) + DVec3::Y, 4);
    assert!(tick_until(world, &slime, LANDING_TICKS, || {
        slime.cube_mob_base().was_on_ground()
    }));
    slime.set_health(10.0);

    let nbt = save(slime.as_ref());
    assert_eq!(nbt.int("Size"), Some(3), "vanilla saves the size less one");
    assert_eq!(nbt.byte("wasOnGround"), Some(1));

    let loaded = fresh_slime(world);
    load(&loaded, &nbt);
    assert_eq!(loaded.size(), 4);
    assert_eq!(loaded.get_max_health(), 16.0);
    assert_eq!(
        loaded.get_health(),
        10.0,
        "the saved health, not a full heal"
    );
    assert_eq!(loaded.base().dimensions(), slime.base().dimensions());
    assert!(loaded.cube_mob_base().was_on_ground());

    let magma_cube = spawn_magma_cube(world, on_floor(4.5, 4.5), 2);
    let loaded = MagmaCubeEntity::new(
        &vanilla_entities::MAGMA_CUBE,
        3,
        DVec3::ZERO,
        Arc::downgrade(world),
    );
    load(&loaded, &save(magma_cube.as_ref()));
    assert_eq!(loaded.size(), 2);
    assert_eq!(
        loaded
            .attributes()
            .lock()
            .required_value(vanilla_attributes::ARMOR),
        6.0
    );
}

#[test]
fn a_bare_size_tag_loads_at_full_health_and_saved_attributes_win() {
    let fixture = field("cube_mob_saving_bare");
    let world = &fixture.world;
    let mut nbt = NbtCompound::new();
    nbt.insert("Size", 2_i32);
    let loaded = fresh_slime(world);
    load(&loaded, &nbt);
    assert_eq!(loaded.size(), 3);
    assert_eq!(
        loaded.get_health(),
        9.0,
        "no saved health means full health"
    );

    let slime = spawn_slime(world, on_floor(0.5, 0.5), 2);
    slime
        .attributes()
        .lock()
        .set_base_value(vanilla_attributes::MAX_HEALTH, 30.0);
    slime.set_health(25.0);
    let loaded = fresh_slime(world);
    load(&loaded, &save(slime.as_ref()));
    assert_eq!(loaded.size(), 2);
    assert_eq!(
        loaded.get_max_health(),
        30.0,
        "a saved max health beats the size's"
    );
    assert_eq!(loaded.get_health(), 25.0);
}
