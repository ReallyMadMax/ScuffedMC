//! Vanilla `LocalMobCapCalculator`: per-player mob caps.

use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use steel_registry::entity_type::MobCategory;
use steel_utils::ChunkPos;

use super::SpawningPlayers;

/// Players near a chunk; few chunks have more than a handful.
type NearbyPlayers = SmallVec<[i32; 4]>;

/// Counts the mobs near each player against the category caps.
///
/// Players are keyed by entity id, which is unique among a world's players.
#[derive(Default)]
pub(crate) struct LocalMobCapCalculator {
    /// Vanilla `playersNearChunk`: a cache of [`SpawningPlayers::players_close_for_spawning`].
    players_near_chunk: FxHashMap<ChunkPos, NearbyPlayers>,
    /// Vanilla `playerMobCounts`, by [`MobCategory::index`].
    player_mob_counts: FxHashMap<i32, [i32; MobCategory::COUNT]>,
}

impl LocalMobCapCalculator {
    /// Forgets every count, keeping the allocations for the next tick.
    pub(crate) fn clear(&mut self) {
        self.players_near_chunk.clear();
        self.player_mob_counts.clear();
    }

    /// Vanilla `addMob`: counts a mob in `pos` for every player near it.
    pub(crate) fn add_mob(
        &mut self,
        players: &SpawningPlayers,
        pos: ChunkPos,
        category: MobCategory,
    ) {
        let near = Self::players_near(&mut self.players_near_chunk, players, pos);
        for &player in near {
            self.player_mob_counts
                .entry(player)
                .or_insert([0; MobCategory::COUNT])[category.index()] += 1;
        }
    }

    /// Vanilla `canSpawn`: whether a player near `pos` is below the category's cap.
    pub(crate) fn can_spawn(
        &mut self,
        players: &SpawningPlayers,
        category: MobCategory,
        pos: ChunkPos,
    ) -> bool {
        let near = Self::players_near(&mut self.players_near_chunk, players, pos);
        near.iter().any(|player| {
            self.player_mob_counts
                .get(player)
                .is_none_or(|counts| counts[category.index()] < category.max_instances_per_chunk())
        })
    }

    /// Vanilla `getPlayersNear`: the cached players close to `pos`.
    fn players_near<'a>(
        players_near_chunk: &'a mut FxHashMap<ChunkPos, NearbyPlayers>,
        players: &SpawningPlayers,
        pos: ChunkPos,
    ) -> &'a NearbyPlayers {
        players_near_chunk
            .entry(pos)
            .or_insert_with(|| players.players_close_for_spawning(pos).collect())
    }
}
