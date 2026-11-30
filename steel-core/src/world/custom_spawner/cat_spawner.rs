//! Vanilla `CatSpawner`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_structure_tags::StructureTag;
use steel_registry::{RegistryEntry as _, vanilla_entities, vanilla_poi_types};
use steel_utils::BlockPos;
use steel_utils::random::{Random as _, RandomSource};

use super::CustomSpawner;
use crate::entity::entities::CatEntity;
use crate::entity::{ENTITIES, Entity as _, EntitySpawnReason, SpawnPlacements, runtime_random};
use crate::poi::OccupationStatus;
use crate::world::{LevelReader as _, ServerLevelAccessor as _, World};

/// Vanilla `TICK_DELAY`: the spawner tries once this many ticks.
const TICK_DELAY: i32 = 1200;
/// Vanilla `tick`: the spot is at least this far from the player on each axis...
const MIN_OFFSET: i32 = 8;
/// ...plus up to this much more.
const OFFSET_SPREAD: i32 = 24;
/// Vanilla `hasChunksAt` margin around the spot.
const LOADED_MARGIN: i32 = 10;
/// Vanilla `isCloseToVillage(spawnPos, 2)`.
const VILLAGE_SECTION_DISTANCE: i32 = 2;
/// Vanilla `spawnInVillage`: more than this many claimed homes within this many blocks...
const VILLAGE_MIN_HOMES: usize = 4;
const VILLAGE_RADIUS: i32 = 48;
/// ...and fewer than this many cats within that and this many blocks up or down.
const VILLAGE_MAX_CATS: usize = 5;
const CAT_COUNT_VERTICAL: f64 = 8.0;
/// Vanilla `spawnInHut`: a hut gets a cat while none is within this many blocks.
const HUT_RADIUS: f64 = 16.0;
/// Vanilla `snapTo(BlockPos)` stands the cat at the bottom middle of the block.
const BLOCK_CENTER_OFFSET: f64 = 0.5;

/// Vanilla `CatSpawner`: once a minute, a stray cat near a random player moves into a
/// village with enough claimed homes, or a cat into a swamp hut without one.
pub(crate) struct CatSpawner {
    next_tick: i32,
}

impl CatSpawner {
    pub(crate) const fn new() -> Self {
        Self { next_tick: 0 }
    }

    /// One spawner tick, rolling with `random` as vanilla rolls with the level's random.
    pub(crate) fn tick_with_random(&mut self, world: &Arc<World>, random: &mut RandomSource) {
        self.next_tick -= 1;
        if self.next_tick > 0 {
            return;
        }
        self.next_tick = TICK_DELAY;
        let Some(player_pos) = Self::random_player_pos(world, random) else {
            return;
        };
        let x = (MIN_OFFSET + random.next_i32_bounded(OFFSET_SPREAD))
            * if random.next_bool() { -1 } else { 1 };
        let z = (MIN_OFFSET + random.next_i32_bounded(OFFSET_SPREAD))
            * if random.next_bool() { -1 } else { 1 };
        let spawn_pos = player_pos.offset(x, 0, z);
        if !world.has_chunks_at(
            spawn_pos.x() - LOADED_MARGIN,
            spawn_pos.z() - LOADED_MARGIN,
            spawn_pos.x() + LOADED_MARGIN,
            spawn_pos.z() + LOADED_MARGIN,
        ) || !SpawnPlacements::is_spawn_position_ok(&vanilla_entities::CAT, world, spawn_pos)
        {
            return;
        }
        if world.is_close_to_village(spawn_pos, VILLAGE_SECTION_DISTANCE) {
            Self::spawn_in_village(world, spawn_pos);
        } else if world.has_structure_with_piece_at(spawn_pos, &StructureTag::CATS_SPAWN_IN) {
            Self::spawn_in_hut(world, spawn_pos);
        }
    }

    /// Vanilla `ServerLevel.getRandomPlayer`: any living player of the world.
    fn random_player_pos(world: &World, random: &mut RandomSource) -> Option<BlockPos> {
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            if player.is_alive() {
                players.push(player.block_position());
            }
            true
        });
        let bound = i32::try_from(players.len())
            .ok()
            .filter(|&bound| bound > 0)?;
        players
            .get(random.next_i32_bounded(bound) as usize)
            .copied()
    }

    /// Vanilla `spawnInVillage`.
    fn spawn_in_village(world: &Arc<World>, spawn_pos: BlockPos) {
        let homes = world.poi_storage.lock().count(
            &|poi_type| poi_type == vanilla_poi_types::HOME.id(),
            spawn_pos,
            VILLAGE_RADIUS,
            OccupationStatus::Occupied,
        );
        if homes > VILLAGE_MIN_HOMES
            && CatEntity::count_near(
                world,
                spawn_pos,
                f64::from(VILLAGE_RADIUS),
                CAT_COUNT_VERTICAL,
            ) < VILLAGE_MAX_CATS
        {
            Self::spawn_cat(world, spawn_pos, false);
        }
    }

    /// Vanilla `spawnInHut`.
    fn spawn_in_hut(world: &Arc<World>, spawn_pos: BlockPos) {
        if CatEntity::count_near(world, spawn_pos, HUT_RADIUS, CAT_COUNT_VERTICAL) == 0 {
            Self::spawn_cat(world, spawn_pos, true);
        }
    }

    /// Vanilla `spawnCat`. Vanilla creates the cat at the origin and finishes its spawn
    /// there, before moving it to `spawn_pos`, so its coat is picked for the origin; so does
    /// Steel.
    fn spawn_cat(world: &Arc<World>, spawn_pos: BlockPos, make_persistent: bool) {
        let Some(cat) = ENTITIES.create(&vanilla_entities::CAT, DVec3::ZERO, Arc::downgrade(world))
        else {
            return;
        };
        let Some(mob) = cat.as_mob() else {
            return;
        };
        let _ = mob.finalize_spawn(
            world,
            world.get_current_difficulty_at(spawn_pos),
            EntitySpawnReason::Natural,
            None,
        );
        if make_persistent {
            mob.set_persistence_required();
        }
        let position = DVec3::new(
            f64::from(spawn_pos.x()) + BLOCK_CENTER_OFFSET,
            f64::from(spawn_pos.y()),
            f64::from(spawn_pos.z()) + BLOCK_CENTER_OFFSET,
        );
        if cat.try_set_position(position).is_err() {
            return;
        }
        cat.set_rotation((0.0, 0.0));
        cat.set_old_position_to_current();
        let _ = world.add_fresh_entity_with_passengers(cat);
    }
}

impl CustomSpawner for CatSpawner {
    fn tick(&mut self, world: &Arc<World>, _spawn_enemies: bool) {
        self.tick_with_random(world, &mut runtime_random());
    }
}
