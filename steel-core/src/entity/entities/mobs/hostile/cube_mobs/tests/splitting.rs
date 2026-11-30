//! Dying cubes splitting into smaller ones.

use steel_registry::vanilla_entities;
use text_components::TextComponent;

use super::{cubes_of_type, field, on_floor, spawn_magma_cube, spawn_slime, tick_until};
use crate::entity::{Entity, Mob, RemovalReason};

/// Death takes 20 ticks before the corpse is removed; allow a little slack.
const DEATH_TICKS: usize = 40;

#[test]
fn a_dying_slime_splits_into_two_to_four_half_size_slimes_keeping_its_name() {
    let fixture = field("cube_mob_split");
    let world = &fixture.world;
    let slime = spawn_slime(world, on_floor(0.5, 0.5), 4);
    slime.set_custom_name(Some(TextComponent::plain("Gloop")));
    slime.set_persistence_required();

    slime.kill(world);
    assert!(
        cubes_of_type(world, &vanilla_entities::SLIME, slime.as_ref()).is_empty(),
        "the slime only splits once its corpse is removed"
    );
    assert!(
        tick_until(world, &slime, DEATH_TICKS, || slime.is_removed()),
        "the dead slime is removed"
    );

    let children = cubes_of_type(world, &vanilla_entities::SLIME, slime.as_ref());
    assert!(
        (2..=4).contains(&children.len()),
        "split into {} slimes",
        children.len()
    );
    for child in &children {
        let cube = child.as_cube_mob().expect("a split slime is a cube mob");
        assert_eq!(cube.size(), 2, "half the parent's size");
        assert_eq!(cube.get_health(), 4.0, "at full health");
        assert_eq!(child.custom_name(), Some(TextComponent::plain("Gloop")));
        assert!(cube.is_persistence_required());
        assert!(
            child.position().distance(slime.position()) < 2.0,
            "next to the parent"
        );
    }
}

#[test]
fn the_smallest_cubes_and_living_ones_do_not_split() {
    let fixture = field("cube_mob_split_none");
    let world = &fixture.world;
    let tiny = spawn_slime(world, on_floor(0.5, 0.5), 1);
    tiny.kill(world);
    assert!(tick_until(world, &tiny, DEATH_TICKS, || tiny.is_removed()));
    assert!(cubes_of_type(world, &vanilla_entities::SLIME, tiny.as_ref()).is_empty());

    let discarded = spawn_slime(world, on_floor(4.5, 4.5), 4);
    discarded.set_removed(RemovalReason::Discarded);
    assert!(
        cubes_of_type(world, &vanilla_entities::SLIME, discarded.as_ref()).is_empty(),
        "a slime that is not dying leaves no children"
    );
}

#[test]
fn a_dying_magma_cube_splits_into_magma_cubes() {
    let fixture = field("cube_mob_split_magma");
    let world = &fixture.world;
    let magma_cube = spawn_magma_cube(world, on_floor(0.5, 0.5), 2);
    magma_cube.kill(world);
    assert!(tick_until(world, &magma_cube, DEATH_TICKS, || {
        magma_cube.is_removed()
    }));

    let children = cubes_of_type(world, &vanilla_entities::MAGMA_CUBE, magma_cube.as_ref());
    assert!((2..=4).contains(&children.len()));
    assert!(
        children
            .iter()
            .all(|child| child.as_cube_mob().is_some_and(|cube| cube.size() == 1))
    );
    assert!(cubes_of_type(world, &vanilla_entities::SLIME, magma_cube.as_ref()).is_empty());
}
