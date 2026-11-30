//! Vanilla `NaturalSpawner`: per-tick mob spawning around players and the creatures chunk
//! generation places.

mod chunk_generation;
mod local_mob_cap_calculator;
mod potential_calculator;
mod spawn_state;
mod spawning_players;
#[cfg(test)]
mod tests;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use glam::DVec3;
use steel_math::DEGREE_360;

use smallvec::SmallVec;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::is_shape_full_block;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::fluid::FluidState;
use steel_registry::mob_spawn_settings::{MobSpawnSettings, SpawnerData, SpawnerList};
use steel_registry::structure::StructureSpawnBoundingBox;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{REGISTRY, RegistryExt as _, vanilla_blocks};
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Identifier, SectionPos};

pub(crate) use local_mob_cap_calculator::LocalMobCapCalculator;
pub(crate) use potential_calculator::PotentialCalculator;
pub(crate) use spawn_state::SpawnState;
pub(crate) use spawning_players::SpawningPlayers;

use super::{
    LevelReader, ServerLevelAccessor as _, SignalQueryContext, environment, is_redstone_conductor,
};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::{
    ENTITIES, Entity as _, EntitySpawnReason, Mob, SharedEntity, SpawnPlacements,
    create_entity_instance,
};
use crate::level_data::RespawnData;
use crate::world::World;

/// Vanilla `SPAWN_DISTANCE_CHUNK`: how far natural spawning reaches from a player, in chunks.
pub(crate) const SPAWN_DISTANCE_CHUNK: i32 = 8;
/// Vanilla `SPAWN_DISTANCE_BLOCK`: how far natural spawning reaches from a player, in blocks.
pub(crate) const SPAWN_DISTANCE_BLOCK: i32 = 128;
/// Vanilla `MAGIC_NUMBER`: the chunks around one player, `(2 * SPAWN_DISTANCE_CHUNK + 1)²`,
/// which the global mob caps are per.
const MAGIC_NUMBER: i32 = (2 * SPAWN_DISTANCE_CHUNK + 1) * (2 * SPAWN_DISTANCE_CHUNK + 1);
/// Vanilla `SPAWNING_CATEGORIES`: every category except misc, in `MobCategory` order.
const SPAWNING_CATEGORIES: [MobCategory; MobCategory::COUNT - 1] = [
    MobCategory::Monster,
    MobCategory::Creature,
    MobCategory::Ambient,
    MobCategory::Axolotls,
    MobCategory::UndergroundWaterCreature,
    MobCategory::WaterCreature,
    MobCategory::WaterAmbient,
];

/// Vanilla `MIN_SPAWN_DISTANCE`: no mob spawns this close to a player or the world spawn, in
/// blocks.
const MIN_SPAWN_DISTANCE: f64 = 24.0;
/// Packs one spawn pass tries (vanilla's `groupCount` bound).
const PACKS_PER_PASS: i32 = 3;
/// A pack first walks `ceil(random * INITIAL_PACK_SIZE_ROLL)` steps, until its entry's count
/// replaces that.
const INITIAL_PACK_SIZE_ROLL: f32 = 4.0;
/// Each pack step moves `nextInt(PACK_STEP_BOUND) - nextInt(PACK_STEP_BOUND)` per axis.
const PACK_STEP_BOUND: i32 = 6;
/// The share of water ambient picks dropped in biomes that reduce them.
const REDUCED_WATER_AMBIENT_SPAWN_CHANCE: f32 = 0.98;
/// Blocks along a chunk's horizontal axes.
const CHUNK_WIDTH: i32 = 16;
/// The highest block offset inside a chunk along a horizontal axis.
const CHUNK_MAX_BLOCK_OFFSET: i32 = CHUNK_WIDTH - 1;
/// Vanilla `BuiltinStructures.FORTRESS`.
const FORTRESS_STRUCTURE: Identifier = Identifier::vanilla_static("fortress");

/// The categories one chunk tick may spawn.
pub(crate) type SpawningCategories = SmallVec<[MobCategory; SPAWNING_CATEGORIES.len()]>;

/// Vanilla `SpawnPredicate` and `AfterSpawnCallback`, which natural spawning passes together.
pub(crate) trait SpawnCallbacks {
    /// Vanilla `SpawnPredicate.test`: a last check before a mob of `entity_type` spawns at `pos`.
    fn can_spawn(&mut self, world: &Arc<World>, entity_type: EntityTypeRef, pos: BlockPos) -> bool;

    /// Vanilla `AfterSpawnCallback.run`: called for each mob added to the world.
    fn after_spawn(&mut self, world: &Arc<World>, mob: &dyn Mob);
}

impl World {
    /// The `NATURAL_MOB_SPAWNS` environment attribute at `pos`.
    pub(crate) fn natural_mob_spawns_at(&self, pos: BlockPos) -> &'static MobSpawnSettings {
        environment::natural_mob_spawns(self.biome_at(pos))
    }

    /// Vanilla `canSpawnEntitiesInChunk`: entities in the chunk tick and the whole chunk is
    /// inside the world border.
    pub(crate) fn can_spawn_entities_in_chunk(&self, pos: ChunkPos) -> bool {
        if !self.entity_manager.can_position_tick(pos) {
            return false;
        }
        let min_x = SectionPos::section_to_block_coord(pos.0.x, 0);
        let min_z = SectionPos::section_to_block_coord(pos.0.y, 0);
        let border = self.world_border_snapshot();
        border.is_block_within_bounds(BlockPos::new(min_x, 0, min_z))
            && border.is_block_within_bounds(BlockPos::new(
                min_x + CHUNK_MAX_BLOCK_OFFSET,
                0,
                min_z + CHUNK_MAX_BLOCK_OFFSET,
            ))
    }

    /// Records the domain's effective respawn data (vanilla `getRespawnData`), as vanilla's
    /// server does before every tick.
    pub(crate) fn set_effective_respawn_data(&self, respawn_data: RespawnData) {
        *self.effective_respawn_data.write() = respawn_data;
    }

    /// Vanilla `ServerChunkCache.spawnEnemies`: whether natural spawning includes monsters.
    pub(crate) fn spawn_enemies(&self) -> bool {
        self.spawn_enemies.load(Ordering::Relaxed)
    }

    /// Vanilla `setSpawnSettings`.
    pub(crate) fn set_spawn_settings(&self, spawn_enemies: bool) {
        self.spawn_enemies.store(spawn_enemies, Ordering::Relaxed);
    }

    /// Vanilla `MinecraftServer.updateMobSpawningFlags` for this world: whether enemies
    /// spawn follows the spawn game rules.
    ///
    /// Like vanilla, this runs at startup and when the difficulty or `spawn_monsters` changes,
    /// but not when `spawn_mobs` does.
    pub(crate) fn update_mob_spawning_flags(&self) {
        self.set_spawn_settings(self.is_spawning_monsters());
    }
}

/// The callbacks of vanilla's debug `spawnCategoryForPosition`: every spawn passes and none
/// is counted.
#[cfg(test)]
pub(crate) struct Unconstrained;

#[cfg(test)]
impl SpawnCallbacks for Unconstrained {
    fn can_spawn(
        &mut self,
        _world: &Arc<World>,
        _entity_type: EntityTypeRef,
        _pos: BlockPos,
    ) -> bool {
        true
    }

    fn after_spawn(&mut self, _world: &Arc<World>, _mob: &dyn Mob) {}
}

/// Vanilla `NaturalSpawner`.
pub(crate) struct NaturalSpawner;

impl NaturalSpawner {
    /// Vanilla `spawnForChunk`: one spawn pass per category still under the local cap.
    pub(crate) fn spawn_for_chunk(
        world: &Arc<World>,
        chunk: ChunkPos,
        state: &mut SpawnState,
        spawning_categories: &[MobCategory],
        random: &mut RandomSource,
    ) {
        for &category in spawning_categories {
            if state.can_spawn_for_category_local(category, chunk) {
                Self::spawn_category_for_chunk(category, world, chunk, state, random);
            }
        }
    }

    /// Vanilla `spawnCategoryForChunk`: a spawn pass from a random position in `chunk`.
    pub(crate) fn spawn_category_for_chunk(
        category: MobCategory,
        world: &Arc<World>,
        chunk: ChunkPos,
        callbacks: &mut dyn SpawnCallbacks,
        random: &mut RandomSource,
    ) {
        let start = Self::get_random_pos_within(world, chunk, random);
        if start.y() > world.get_min_y() {
            Self::spawn_category_for_position(category, world, chunk, start, callbacks, random);
        }
    }

    /// Vanilla `spawnCategoryForPosition`: up to three packs of one weighted spawn entry
    /// each, wandering out from `start` at its height.
    pub(crate) fn spawn_category_for_position(
        category: MobCategory,
        world: &Arc<World>,
        chunk: ChunkPos,
        start: BlockPos,
        callbacks: &mut dyn SpawnCallbacks,
        random: &mut RandomSource,
    ) {
        let y_start = start.y();
        if is_redstone_conductor(world, world.get_block_state(start), start) {
            return;
        }
        let mut cluster_size = 0;
        for _ in 0..PACKS_PER_PASS {
            let mut x = start.x();
            let mut z = start.z();
            let mut current_spawn_data: Option<&'static SpawnerData> = None;
            let mut group_data = None;
            let mut max = (random.next_f32() * INITIAL_PACK_SIZE_ROLL).ceil() as i32;
            let mut group_size = 0;
            let mut step = 0;
            while step < max {
                step += 1;
                x += random.next_i32_bounded(PACK_STEP_BOUND)
                    - random.next_i32_bounded(PACK_STEP_BOUND);
                z += random.next_i32_bounded(PACK_STEP_BOUND)
                    - random.next_i32_bounded(PACK_STEP_BOUND);
                let pos = BlockPos::new(x, y_start, z);
                let spawn_position = pos.get_bottom_center();
                let Some(nearest_player) = world.get_nearest_player(spawn_position, -1.0, false)
                else {
                    continue;
                };
                let nearest_player_distance_sqr =
                    nearest_player.position().distance_squared(spawn_position);
                if !Self::is_right_distance_to_player_and_spawn_point(
                    world,
                    chunk,
                    pos,
                    nearest_player_distance_sqr,
                ) {
                    continue;
                }
                let spawn_data = if let Some(spawn_data) = current_spawn_data {
                    spawn_data
                } else {
                    let Some(next_spawn_data) =
                        Self::get_random_spawn_mob_at(world, category, random, pos)
                    else {
                        break;
                    };
                    current_spawn_data = Some(next_spawn_data);
                    max = next_spawn_data.count.sample(random);
                    next_spawn_data
                };
                if !Self::is_valid_spawn_position_for_type(
                    world,
                    category,
                    spawn_data,
                    pos,
                    nearest_player_distance_sqr,
                    random,
                ) || !callbacks.can_spawn(world, spawn_data.entity_type, pos)
                {
                    continue;
                }
                let Some(entity) =
                    Self::get_mob_for_spawn(world, spawn_data.entity_type, spawn_position)
                else {
                    return;
                };
                let Some(mob) = entity.as_mob() else {
                    return;
                };
                entity.set_rotation((random.next_f32() * DEGREE_360, 0.0));
                entity.base().set_old_rotation_to_current();
                if !Self::is_valid_position_for_mob(world, mob, nearest_player_distance_sqr) {
                    continue;
                }
                group_data = mob.finalize_spawn(
                    world,
                    world.get_current_difficulty_at(mob.block_position()),
                    EntitySpawnReason::Natural,
                    group_data,
                );
                cluster_size += 1;
                group_size += 1;
                world.add_fresh_entity_with_passengers(Arc::clone(&entity));
                callbacks.after_spawn(world, mob);
                if cluster_size >= mob.max_spawn_cluster_size() {
                    return;
                }
                if mob.is_max_group_size_reached(group_size) {
                    break;
                }
            }
        }
    }

    /// Vanilla `isRightDistanceToPlayerAndSpawnPoint`: away from the nearest player and the
    /// world spawn, and in the pass's chunk or one whose entities tick.
    fn is_right_distance_to_player_and_spawn_point(
        world: &World,
        chunk: ChunkPos,
        pos: BlockPos,
        nearest_player_distance_sqr: f64,
    ) -> bool {
        if nearest_player_distance_sqr <= MIN_SPAWN_DISTANCE * MIN_SPAWN_DISTANCE {
            return false;
        }
        let near_world_spawn = {
            let respawn_data = world.effective_respawn_data.read();
            respawn_data.dimension() == &world.key
                && respawn_data
                    .pos()
                    .closer_to_center_than(pos.get_bottom_center(), MIN_SPAWN_DISTANCE)
        };
        if near_world_spawn {
            return false;
        }
        let pos_chunk = ChunkPos::from_block_pos(pos);
        pos_chunk == chunk || world.can_spawn_entities_in_chunk(pos_chunk)
    }

    /// Vanilla `isValidSpawnPositionForType` (misspelled there): whether a mob of the entry's type may spawn at
    /// `pos`, `nearest_player_distance_sqr` from the nearest player.
    ///
    /// Steel also refuses types it has not implemented, where vanilla would create the mob.
    fn is_valid_spawn_position_for_type(
        world: &Arc<World>,
        category: MobCategory,
        spawner_data: &SpawnerData,
        pos: BlockPos,
        nearest_player_distance_sqr: f64,
        random: &mut RandomSource,
    ) -> bool {
        let entity_type = spawner_data.entity_type;
        let type_category = entity_type.mob_category;
        if type_category == MobCategory::Misc {
            return false;
        }
        let despawn_distance = f64::from(type_category.despawn_distance());
        if !entity_type.can_spawn_far_from_player
            && nearest_player_distance_sqr > despawn_distance * despawn_distance
        {
            return false;
        }
        if !entity_type.summonable
            || !ENTITIES.has_factory(entity_type)
            || !Self::can_spawn_mob_at(world, category, spawner_data, pos)
        {
            return false;
        }
        if !SpawnPlacements::is_spawn_position_ok(entity_type, world, pos) {
            return false;
        }
        if !SpawnPlacements::check_spawn_rules(
            entity_type,
            world,
            EntitySpawnReason::Natural,
            pos,
            random,
        ) {
            return false;
        }
        let spawn_position = pos.get_bottom_center();
        world.no_collision(entity_type.spawn_aabb(
            spawn_position.x,
            spawn_position.y,
            spawn_position.z,
        ))
    }

    /// Vanilla `getMobForSpawn`: a fresh mob of `entity_type` at `position`.
    fn get_mob_for_spawn(
        world: &Arc<World>,
        entity_type: EntityTypeRef,
        position: DVec3,
    ) -> Option<SharedEntity> {
        let entity = create_entity_instance(world, entity_type, position).ok();
        if entity.as_ref().is_some_and(|entity| entity.is_mob()) {
            return entity;
        }
        log::warn!("Can't spawn entity of type: {}", entity_type.key);
        None
    }

    /// Vanilla `isValidPositionForMob`: the mob would not despawn at once, and its own spawn
    /// and obstruction checks pass.
    fn is_valid_position_for_mob(
        world: &Arc<World>,
        mob: &dyn Mob,
        nearest_player_distance_sqr: f64,
    ) -> bool {
        let despawn_distance = f64::from(mob.entity_type().mob_category.despawn_distance());
        if nearest_player_distance_sqr > despawn_distance * despawn_distance
            && mob.remove_when_far_away(nearest_player_distance_sqr)
        {
            return false;
        }
        mob.check_spawn_rules(world, EntitySpawnReason::Natural)
            && mob.check_spawn_obstruction(world)
    }

    /// Vanilla `getRandomSpawnMobAt`: a weighted spawn entry offered at `pos`, rarely one for
    /// water ambient mobs in biomes that reduce them.
    fn get_random_spawn_mob_at(
        world: &World,
        category: MobCategory,
        random: &mut RandomSource,
        pos: BlockPos,
    ) -> Option<&'static SpawnerData> {
        if category == MobCategory::WaterAmbient
            && world
                .biome_at(pos)
                .is_some_and(|biome| biome.has_tag(&BiomeTag::REDUCE_WATER_AMBIENT_SPAWNS))
            && random.next_f32() < REDUCED_WATER_AMBIENT_SPAWN_CHANCE
        {
            return None;
        }
        Self::mobs_at(world, category, pos).get_random(random)
    }

    /// Vanilla `canSpawnMobAt`: whether `pos` still offers the entry.
    fn can_spawn_mob_at(
        world: &World,
        category: MobCategory,
        spawner_data: &SpawnerData,
        pos: BlockPos,
    ) -> bool {
        Self::mobs_at(world, category, pos).contains(spawner_data)
    }

    /// Vanilla `mobsAt`: the spawns a nether fortress, another structure's spawn override or
    /// the biome offers at `pos`.
    pub(crate) fn mobs_at(
        world: &World,
        category: MobCategory,
        pos: BlockPos,
    ) -> &'static SpawnerList {
        if Self::is_in_nether_fortress_bounds(pos, world, category) {
            return Self::fortress_enemies();
        }
        Self::get_mobs_at(world, category, pos)
    }

    /// Vanilla `NetherFortressStructure.FORTRESS_ENEMIES`, which vanilla also writes into the
    /// fortress structure's monster spawn override.
    fn fortress_enemies() -> &'static SpawnerList {
        REGISTRY
            .structures
            .by_key(&FORTRESS_STRUCTURE)
            .and_then(|fortress| fortress.spawn_override(MobCategory::Monster))
            .map_or_else(
                || MobSpawnSettings::empty().get_mobs_to_spawn(MobCategory::Monster),
                |spawn_override| &spawn_override.spawns,
            )
    }

    /// Vanilla `ChunkGenerator.getMobsAt`: a structure's spawn override for the category if
    /// `pos` is inside it, otherwise the biome's spawns.
    fn get_mobs_at(world: &World, category: MobCategory, pos: BlockPos) -> &'static SpawnerList {
        let structure_spawns = world.visit_structure_starts_at(pos, |structure, start| {
            let Some(spawn_override) = REGISTRY
                .structures
                .by_key(structure)
                .and_then(|structure| structure.spawn_override(category))
            else {
                return ControlFlow::Continue(());
            };
            let inside = match spawn_override.bounding_box {
                StructureSpawnBoundingBox::Piece => start
                    .pieces
                    .iter()
                    .any(|piece| piece.bounding_box.contains_blockpos(pos)),
                StructureSpawnBoundingBox::Full => start
                    .bounding_box
                    .is_some_and(|bounding_box| bounding_box.contains_blockpos(pos)),
            };
            if inside {
                ControlFlow::Break(&spawn_override.spawns)
            } else {
                ControlFlow::Continue(())
            }
        });
        structure_spawns
            .unwrap_or_else(|| world.natural_mob_spawns_at(pos).get_mobs_to_spawn(category))
    }

    /// Vanilla `isInNetherFortressBounds`: a monster spawn on nether bricks inside a fortress.
    pub(crate) fn is_in_nether_fortress_bounds(
        pos: BlockPos,
        world: &World,
        category: MobCategory,
    ) -> bool {
        if category != MobCategory::Monster
            || world.get_block_state(pos.below()).get_block() != &vanilla_blocks::NETHER_BRICKS
        {
            return false;
        }
        world
            .visit_structure_starts_at(pos, |structure, start| {
                if structure == &FORTRESS_STRUCTURE
                    && start
                        .bounding_box
                        .is_some_and(|bounding_box| bounding_box.contains_blockpos(pos))
                {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .is_some()
    }

    /// Vanilla `getRandomPosWithin`: a random column of `chunk`, at a random height up to just
    /// above its surface.
    pub(crate) fn get_random_pos_within(
        world: &World,
        chunk: ChunkPos,
        random: &mut RandomSource,
    ) -> BlockPos {
        let x =
            SectionPos::section_to_block_coord(chunk.0.x, 0) + random.next_i32_bounded(CHUNK_WIDTH);
        let z =
            SectionPos::section_to_block_coord(chunk.0.y, 0) + random.next_i32_bounded(CHUNK_WIDTH);
        // Vanilla's chunk height is the top block; one above it is the first empty block.
        let top_empty_y = world
            .height_at(HeightmapType::WorldSurface, x, z)
            .unwrap_or_else(|| world.get_min_y());
        let y = random.next_i32_between(world.get_min_y(), top_empty_y);
        BlockPos::new(x, y, z)
    }

    /// Vanilla `isValidEmptySpawnBlock`: whether a mob of `entity_type` may occupy `pos`.
    pub(crate) fn is_valid_empty_spawn_block(
        level: &dyn LevelReader,
        pos: BlockPos,
        state: BlockStateId,
        fluid_state: FluidState,
        entity_type: EntityTypeRef,
    ) -> bool {
        let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());
        let collision_shape =
            behavior.get_collision_shape(state, level, pos, BlockCollisionContext::empty());
        if is_shape_full_block(collision_shape) {
            return false;
        }
        if behavior.is_signal_source(state, SignalQueryContext::DEFAULT) {
            return false;
        }
        if !fluid_state.is_empty() {
            return false;
        }
        !state
            .get_block()
            .has_tag(&BlockTag::PREVENT_MOB_SPAWNING_INSIDE)
            && !SpawnPlacements::is_block_dangerous(entity_type, state)
    }

    /// Vanilla `getFilteredSpawningCategories`: the categories below their global cap,
    /// without monsters unless `spawn_enemies` and without persistent categories unless
    /// `spawn_persistent`.
    pub(crate) fn get_filtered_spawning_categories(
        state: &SpawnState,
        spawn_enemies: bool,
        spawn_persistent: bool,
    ) -> SpawningCategories {
        SPAWNING_CATEGORIES
            .into_iter()
            .filter(|&category| {
                (spawn_enemies || category.is_friendly())
                    && (spawn_persistent || !category.is_persistent())
                    && state.can_spawn_for_category_global(category)
            })
            .collect()
    }
}
