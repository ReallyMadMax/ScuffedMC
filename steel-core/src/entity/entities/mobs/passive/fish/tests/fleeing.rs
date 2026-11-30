//! What fish swim away from.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::types::GameType;

use super::{IN_WATER, ON_LAND, pool, spawn, spawn_player};
use crate::entity::abstract_fish::avoids;
use crate::entity::entities::PigEntity;
use crate::entity::next_entity_id;

#[test]
fn fish_flee_players_but_not_spectators_or_other_mobs() {
    let fixture = pool("fish_flee_players");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    let pig = spawn(
        world,
        PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );

    assert!(avoids(player.as_ref()));
    assert!(!avoids(pig.as_ref()));
    player.restore_game_modes(GameType::Spectator, None);
    assert!(!avoids(player.as_ref()));
}
