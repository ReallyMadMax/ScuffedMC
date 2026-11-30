//! Vanilla `NaturalSpawner.SpawnState`: the mob counts one tick of spawning works against.

use std::sync::{Arc, LazyLock};

use rustc_hash::FxHashSet;
use steel_registry::REGISTRY;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::mob_spawn_settings::MobSpawnCost;
use steel_utils::{BlockPos, ChunkPos, Identifier};

use super::{
    LocalMobCapCalculator, MAGIC_NUMBER, PotentialCalculator, SpawnCallbacks, SpawningPlayers,
};
use crate::entity::{Mob, SharedEntity};
use crate::world::World;

/// The types some biome's `natural_mob_spawns` gives a spawn cost.
static TYPES_WITH_SPAWN_COSTS: LazyLock<FxHashSet<Identifier>> = LazyLock::new(|| {
    REGISTRY
        .biomes
        .iter()
        .flat_map(|(_, biome)| biome.natural_mob_spawns.spawn_cost_types())
        .map(|entity_type| entity_type.key.clone())
        .collect()
});

/// Mob counts, spawn potential and local caps for one tick of natural spawning.
///
/// Steel keeps one state per world and rebuilds it every tick with [`Self::create`], reusing
/// its allocations; vanilla builds a fresh one.
#[derive(Default)]
pub(crate) struct SpawnState {
    spawnable_chunk_count: i32,
    /// Vanilla `mobCategoryCounts`, by [`MobCategory::index`].
    mob_category_counts: [i32; MobCategory::COUNT],
    spawn_potential: PotentialCalculator,
    players: SpawningPlayers,
    local_mob_cap_calculator: LocalMobCapCalculator,
    /// Vanilla `lastCheckedPos` and `lastCheckedType`.
    last_checked: Option<(BlockPos, EntityTypeRef)>,
    last_charge: f64,
    /// The entities counted this tick, kept to reuse the allocation.
    entities: Vec<SharedEntity>,
}

impl SpawnState {
    /// Vanilla `NaturalSpawner.createState`: captures the players and counts the world's
    /// non-persistent mobs in loaded chunks.
    pub(crate) fn create(&mut self, world: &Arc<World>) {
        self.players.capture(world);
        self.spawnable_chunk_count =
            i32::try_from(self.players.natural_spawn_chunk_count()).unwrap_or(i32::MAX);
        self.mob_category_counts = [0; MobCategory::COUNT];
        self.spawn_potential.clear();
        self.local_mob_cap_calculator.clear();
        self.last_checked = None;
        self.last_charge = 0.0;

        world
            .entity_manager()
            .collect_accessible_entities(&mut self.entities);
        for entity in &self.entities {
            let mob = entity.as_mob();
            if mob.is_some_and(|mob| {
                mob.is_persistence_required() || mob.requires_custom_persistence()
            }) {
                continue;
            }
            let entity_type = entity.entity_type();
            let category = entity_type.mob_category;
            if category == MobCategory::Misc {
                continue;
            }
            let pos = entity.block_position();
            let chunk = ChunkPos::from_block_pos(pos);
            // Vanilla's chunk getter only reports Full chunks.
            if world.chunk_map.with_full_chunk(chunk, |_| ()).is_none() {
                continue;
            }
            if let Some(cost) = Self::mob_spawn_cost(world, entity_type, pos) {
                self.spawn_potential.add_charge(pos, cost.charge);
            }
            if mob.is_some() {
                self.local_mob_cap_calculator
                    .add_mob(&self.players, chunk, category);
            }
            self.mob_category_counts[category.index()] += 1;
        }
        // The entity handles are only needed while counting.
        self.entities.clear();
    }

    /// The `NATURAL_MOB_SPAWNS` cost of `entity_type` at `pos`.
    ///
    /// Only a few types cost anything in any biome, so the biome lookup is skipped for
    /// the rest; the result is the same.
    fn mob_spawn_cost(
        world: &World,
        entity_type: EntityTypeRef,
        pos: BlockPos,
    ) -> Option<MobSpawnCost> {
        if !TYPES_WITH_SPAWN_COSTS.contains(&entity_type.key) {
            return None;
        }
        world
            .natural_mob_spawns_at(pos)
            .get_mob_spawn_cost(entity_type)
    }

    /// The players this tick's spawning measures against.
    pub(crate) const fn players(&self) -> &SpawningPlayers {
        &self.players
    }

    /// Vanilla `getSpawnableChunkCount`.
    #[cfg(test)]
    pub(crate) const fn spawnable_chunk_count(&self) -> i32 {
        self.spawnable_chunk_count
    }

    /// Vanilla `getMobCategoryCounts`, by [`MobCategory::index`].
    #[cfg(test)]
    pub(crate) const fn mob_category_counts(&self) -> &[i32; MobCategory::COUNT] {
        &self.mob_category_counts
    }

    /// Vanilla `canSpawnForCategoryGlobal`: whether the world is below the category's cap,
    /// scaled by the spawnable chunks.
    pub(crate) const fn can_spawn_for_category_global(&self, category: MobCategory) -> bool {
        let max_mob_count =
            category.max_instances_per_chunk() * self.spawnable_chunk_count / MAGIC_NUMBER;
        self.mob_category_counts[category.index()] < max_mob_count
    }

    /// Vanilla `canSpawnForCategoryLocal`: whether a player near `chunk` is below the
    /// category's per-player cap.
    pub(crate) fn can_spawn_for_category_local(
        &mut self,
        category: MobCategory,
        chunk: ChunkPos,
    ) -> bool {
        self.local_mob_cap_calculator
            .can_spawn(&self.players, category, chunk)
    }
}

impl SpawnCallbacks for SpawnState {
    /// Vanilla `SpawnState.canSpawn`: whether the spawn potential leaves room for a mob of
    /// `entity_type` at `pos`.
    fn can_spawn(&mut self, world: &Arc<World>, entity_type: EntityTypeRef, pos: BlockPos) -> bool {
        self.last_checked = Some((pos, entity_type));
        let Some(cost) = world
            .natural_mob_spawns_at(pos)
            .get_mob_spawn_cost(entity_type)
        else {
            self.last_charge = 0.0;
            return true;
        };
        self.last_charge = cost.charge;
        let energy_change = self
            .spawn_potential
            .get_potential_energy_change(pos, cost.charge);
        energy_change <= cost.energy_budget
    }

    /// Vanilla `SpawnState.afterSpawn`: counts the new mob.
    fn after_spawn(&mut self, world: &Arc<World>, mob: &dyn Mob) {
        let entity_type = mob.entity_type();
        let pos = mob.block_position();
        let charge = if self.last_checked == Some((pos, entity_type)) {
            self.last_charge
        } else {
            world
                .natural_mob_spawns_at(pos)
                .get_mob_spawn_cost(entity_type)
                .map_or(0.0, |cost| cost.charge)
        };
        self.spawn_potential.add_charge(pos, charge);
        let category = entity_type.mob_category;
        self.mob_category_counts[category.index()] += 1;
        self.local_mob_cap_calculator.add_mob(
            &self.players,
            ChunkPos::from_block_pos(pos),
            category,
        );
    }
}
