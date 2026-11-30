use std::sync::Arc;

use super::{Sensor, follow_range, is_entity_attackable, is_entity_targetable};
use crate::entity::ai::brain::memory::{self, MemoryKey, PlayerHandle, PlayerList};
use crate::entity::{Entity, LivingEntity};
use crate::world::World;

/// Remembers the players within follow range, closest first, and which of them are
/// visible and attackable (vanilla `PlayerSensor`).
pub struct PlayerSensor;

impl PlayerSensor {
    pub(super) fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: LivingEntity> Sensor<E> for PlayerSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_PLAYERS.key(),
            memory::NEAREST_VISIBLE_PLAYER.key(),
            memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER.key(),
            memory::NEAREST_VISIBLE_ATTACKABLE_PLAYERS.key(),
        ]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        let follow_distance = follow_range(body);
        let position = body.position();
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            if !player.is_spectator()
                && player.distance_to_sqr(position) < follow_distance * follow_distance
            {
                players.push(PlayerHandle::new(Arc::clone(player)));
            }
            true
        });
        players.sort_by(|left, right| {
            left.distance_to_sqr(position)
                .total_cmp(&right.distance_to_sqr(position))
        });

        let visible_players: Vec<PlayerHandle> = players
            .iter()
            .filter(|player| is_entity_targetable(world, body, player.player().as_ref()))
            .cloned()
            .collect();
        let visible_attackable_players: Vec<PlayerHandle> = visible_players
            .iter()
            .filter(|player| is_entity_attackable(world, body, player.player().as_ref()))
            .cloned()
            .collect();

        let brain = body.living_base().brain();
        brain.set_memory(&memory::NEAREST_PLAYERS, PlayerList::new(players));
        brain.set_memory_or_erase(
            &memory::NEAREST_VISIBLE_PLAYER,
            visible_players.first().cloned(),
        );
        let nearest_visible_attackable_player = visible_attackable_players.first().cloned();
        brain.set_memory(
            &memory::NEAREST_VISIBLE_ATTACKABLE_PLAYERS,
            PlayerList::new(visible_attackable_players),
        );
        brain.set_memory_or_erase(
            &memory::NEAREST_VISIBLE_ATTACKABLE_PLAYER,
            nearest_visible_attackable_player,
        );
    }
}
