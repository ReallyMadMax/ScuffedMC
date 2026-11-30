//! Cubes hurting the players and iron golems they bump into.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;

use super::{field, on_floor, spawn_magma_cube, spawn_slime};
use crate::entity::entities::{IronGolemEntity, PigEntity};
use crate::entity::{Entity, LivingEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::TestPlayerBuilder;
use crate::world::World;

fn spawn_golem(world: &Arc<World>, position: DVec3) -> Arc<IronGolemEntity> {
    let golem = Arc::new(IronGolemEntity::new(
        &vanilla_entities::IRON_GOLEM,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<IronGolemEntity>::clone(&golem))
        .expect("the golem attaches to the loaded chunk");
    golem
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn only_slimes_larger_than_the_smallest_hurt_what_they_touch() {
    let fixture = field("cube_mob_contact_slime");
    let world = &fixture.world;
    for (size, hurts) in [(1, false), (2, true)] {
        let x = f64::from(size) * 8.0;
        let golem = spawn_golem(world, on_floor(x + 0.5, 0.5));
        let player = spawn_player(world, &format!("Touched{size}"), on_floor(x + 0.5, 4.5));
        let near_golem = spawn_slime(world, on_floor(x + 0.5, 1.5), size);
        let near_player = spawn_slime(world, on_floor(x + 0.5, 5.5), size);
        let golem_health = golem.get_health();
        let player_health = player.get_health();

        near_golem.push_entity(golem.as_ref());
        Arc::clone(&near_player).player_touch(&player);

        assert_eq!(
            golem.get_health() < golem_health,
            hurts,
            "size {size} slime against an iron golem"
        );
        assert_eq!(
            player.get_health() < player_health,
            hurts,
            "size {size} slime against a player"
        );
        if hurts {
            assert_eq!(
                player_health - player.get_health(),
                size as f32,
                "a slime hits for its size"
            );
        }
    }
}

#[test]
fn even_the_smallest_magma_cubes_hurt_and_hit_two_harder() {
    let fixture = field("cube_mob_contact_magma");
    let world = &fixture.world;
    let player = spawn_player(world, "Scorched", on_floor(0.5, 0.5));
    let magma_cube = spawn_magma_cube(world, on_floor(0.5, 1.5), 1);
    let health = player.get_health();

    Arc::clone(&magma_cube).player_touch(&player);

    assert_eq!(health - player.get_health(), 3.0);
}

#[test]
fn cubes_only_hurt_the_iron_golems_they_bump_into() {
    let fixture = field("cube_mob_contact_other_mobs");
    let world = &fixture.world;
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        on_floor(0.5, 0.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    let slime = spawn_slime(world, on_floor(0.5, 1.5), 2);
    let health = pig.get_health();

    slime.push_entity(pig.as_ref());

    assert_eq!(pig.get_health(), health);
}

#[test]
fn cubes_out_of_reach_do_not_hurt() {
    let fixture = field("cube_mob_contact_reach");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(0.5, 0.5));
    let slime = spawn_slime(world, on_floor(0.5, 8.5), 2);
    let health = golem.get_health();

    slime.push_entity(golem.as_ref());

    assert_eq!(golem.get_health(), health);
}
