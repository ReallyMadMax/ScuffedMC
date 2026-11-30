//! The players natural spawning measures against, captured once per tick.

use glam::DVec3;
use rustc_hash::FxHashSet;
use steel_utils::{ChunkPos, SectionPos};

use super::{SPAWN_DISTANCE_BLOCK, SPAWN_DISTANCE_CHUNK};
use crate::entity::Entity as _;
use crate::world::World;

/// Vanilla `ChunkMap.euclideanDistanceSquared` offset: distances run from a chunk's
/// center block.
const CHUNK_CENTER_BLOCK_OFFSET: i32 = 8;

/// Vanilla's natural-spawn view of the players: the `DistanceManager` natural-spawn chunk
/// counter, and the `ChunkMap` checks of how close players are to a chunk.
///
/// Vanilla updates the counter as players move; Steel recaptures it each tick from the
/// chunk every player's ticket view is centered on.
#[derive(Default)]
pub(crate) struct SpawningPlayers {
    /// Non-spectator players by entity id and position: vanilla
    /// `playerIsCloseEnoughForSpawning` ignores spectators.
    players: Vec<(i32, DVec3)>,
    /// Vanilla `naturalSpawnChunkCounter`: the chunks within `SPAWN_DISTANCE_CHUNK`
    /// (chessboard) of a chunk with a tracked player. Spectators count, as vanilla's
    /// default `spectatorsGenerateChunks` lets them.
    chunks: FxHashSet<ChunkPos>,
}

impl SpawningPlayers {
    /// Replaces the snapshot with the world's current players, reusing the allocations.
    pub(crate) fn capture(&mut self, world: &World) {
        self.players.clear();
        self.chunks.clear();
        world.players.iter_players(|_, player| {
            if !player.is_spectator() {
                self.players.push((player.id(), player.position()));
            }
            let view = *player.last_tracking_view.lock();
            if let Some(view) = view {
                let ChunkPos(center) = view.center;
                for x in center.x - SPAWN_DISTANCE_CHUNK..=center.x + SPAWN_DISTANCE_CHUNK {
                    for z in center.y - SPAWN_DISTANCE_CHUNK..=center.y + SPAWN_DISTANCE_CHUNK {
                        self.chunks.insert(ChunkPos::new(x, z));
                    }
                }
            }
            true
        });
    }

    /// Vanilla `getNaturalSpawnChunkCount`.
    pub(crate) fn natural_spawn_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Vanilla `getSpawnCandidateChunks`, in no particular order.
    pub(crate) fn spawn_candidate_chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.iter().copied()
    }

    /// Vanilla `anyPlayerCloseEnoughForSpawningInternal`.
    pub(crate) fn any_player_close_enough_for_spawning(&self, chunk: ChunkPos) -> bool {
        self.players
            .iter()
            .any(|&(_, position)| Self::is_close_enough_for_spawning(position, chunk))
    }

    /// Vanilla `getPlayersCloseForSpawning`: the entity ids of the players close enough to
    /// `chunk`, none when no tracked player is within `SPAWN_DISTANCE_CHUNK`.
    pub(crate) fn players_close_for_spawning(
        &self,
        chunk: ChunkPos,
    ) -> impl Iterator<Item = i32> + '_ {
        let has_players_nearby = self.chunks.contains(&chunk);
        self.players
            .iter()
            .filter(move |&&(_, position)| {
                has_players_nearby && Self::is_close_enough_for_spawning(position, chunk)
            })
            .map(|&(id, _)| id)
    }

    /// Vanilla `playerIsCloseEnoughForSpawning` for a non-spectator player.
    fn is_close_enough_for_spawning(position: DVec3, chunk: ChunkPos) -> bool {
        let dx = f64::from(SectionPos::section_to_block_coord(
            chunk.0.x,
            CHUNK_CENTER_BLOCK_OFFSET,
        )) - position.x;
        let dz = f64::from(SectionPos::section_to_block_coord(
            chunk.0.y,
            CHUNK_CENTER_BLOCK_OFFSET,
        )) - position.z;
        let max_distance = f64::from(SPAWN_DISTANCE_BLOCK);
        dx * dx + dz * dz < max_distance * max_distance
    }
}
