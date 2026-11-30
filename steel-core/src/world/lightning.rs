//! Natural lightning during thunderstorms: vanilla `ServerLevel.tickThunder` and the
//! lightning-rod and living-entity target search it strikes through.

use std::sync::Arc;

use glam::DVec3;

use rand::{Rng, RngExt as _};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_game_rules::SPAWN_MOBS;
use steel_registry::{vanilla_entities, vanilla_poi_types};
use steel_utils::{BlockPos, ChunkPos, SectionPos, WorldAabb};

use super::{HeightmapType, RegistryEntry as _, World};
use crate::chunk::full_chunk::BlockRandomPositionGenerator;
use crate::entity::entities::{LightningBoltEntity, SkeletonHorseEntity};
use crate::entity::{AgeableMob as _, next_entity_id};
use crate::poi::OccupationStatus;

/// Vanilla `random.nextInt(100000) == 0`: each thundering spawning chunk strikes with one
/// chance in this many per tick.
const THUNDER_CHANCE: i32 = 100_000;
/// Vanilla's `0.01`: a strike becomes a skeleton trap with this chance per point of
/// effective local difficulty.
const SKELETON_TRAP_CHANCE_PER_DIFFICULTY: f64 = 0.01;
/// Vanilla `findLightningRod` search radius, in blocks.
const LIGHTNING_ROD_SEARCH_RADIUS: i32 = 128;
/// Vanilla's `inflate(3.0)`: living targets are searched this far around the struck column.
const LIVING_TARGET_SEARCH_INFLATION: f64 = 3.0;
/// Vanilla's `above(2)`: a strike at the bottom of an empty column moves this far up.
const EMPTY_COLUMN_RAISE: i32 = 2;

impl World {
    /// Vanilla `ServerLevel.tickThunder`: rolls a strike for this spawning chunk.
    ///
    /// Steel seeds vanilla's shared random-position LCG per strike from `random`, as
    /// random block ticks seed it per tick.
    pub(crate) fn tick_thunder(self: &Arc<Self>, chunk_pos: ChunkPos, random: &mut dyn Rng) {
        let raining = self.is_raining();
        if !(raining && self.is_thundering() && random.random_range(0..THUNDER_CHANCE) == 0) {
            return;
        }
        let (local_x, local_y, local_z) =
            BlockRandomPositionGenerator::from_seed(random.random()).next_local();
        let random_pos = BlockPos::new(
            SectionPos::section_to_block_coord(chunk_pos.0.x, local_x as i32),
            local_y as i32,
            SectionPos::section_to_block_coord(chunk_pos.0.y, local_z as i32),
        );
        let pos = self.find_lightning_target_around(random_pos, random);
        if !self.is_raining_at(pos) {
            return;
        }

        let difficulty = self.get_current_difficulty_at(pos);
        let is_trap = self.get_game_rule(&SPAWN_MOBS)
            && random.random::<f64>()
                < f64::from(difficulty.effective_difficulty())
                    * SKELETON_TRAP_CHANCE_PER_DIFFICULTY
            && !self
                .get_block_state(pos.below())
                .get_block()
                .has_tag(&BlockTag::LIGHTNING_RODS);
        if is_trap {
            let horse = SkeletonHorseEntity::new(
                &vanilla_entities::SKELETON_HORSE,
                next_entity_id(),
                DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z())),
                Arc::downgrade(self),
            );
            horse.set_trap(true);
            horse.set_age(0);
            if let Err(error) = self.try_add_entity(Arc::new(horse)) {
                log::debug!("failed to add the skeleton trap horse at {pos:?}: {error}");
            }
        }

        let bolt = LightningBoltEntity::new(
            &vanilla_entities::LIGHTNING_BOLT,
            next_entity_id(),
            pos.get_bottom_center(),
            Arc::downgrade(self),
        );
        bolt.set_visual_only(is_trap);
        if let Err(error) = self.try_add_entity(Arc::new(bolt)) {
            log::debug!("failed to add natural lightning at {pos:?}: {error}");
        }
    }

    /// Vanilla `ServerLevel.findLightningTargetAround`: the closest open-sky lightning rod,
    /// else a random living entity under open sky in the column, else the column's top.
    pub(crate) fn find_lightning_target_around(
        &self,
        pos: BlockPos,
        random: &mut dyn Rng,
    ) -> BlockPos {
        let mut center = self.heightmap_pos(HeightmapType::MotionBlocking, pos);
        if let Some(lightning_rod_target) = self.find_lightning_rod(center) {
            return lightning_rod_target;
        }

        let search =
            WorldAabb::encapsulating_full_blocks(center, center.at_y(self.get_max_y() + 1))
                .inflate(LIVING_TARGET_SEARCH_INFLATION);
        let entities = self.get_entities_of_class_matching(&search, |entity| {
            entity.as_living_entity().is_some()
                && entity.is_alive()
                && self.can_see_sky(entity.block_position())
        });
        if !entities.is_empty() {
            return entities[random.random_range(0..entities.len())].block_position();
        }

        if center.y() == self.get_min_y() - 1 {
            center = center.above_n(EMPTY_COLUMN_RAISE);
        }
        center
    }

    /// Vanilla `ServerLevel.findLightningRod`: the block above the closest lightning rod
    /// that tops its column.
    ///
    /// Equally close rods resolve in POI storage order, which differs from vanilla's.
    fn find_lightning_rod(&self, center: BlockPos) -> Option<BlockPos> {
        let lightning_rod = vanilla_poi_types::LIGHTNING_ROD.try_id()?;
        // Collect first: the surface filter reads chunks, which must not run under the
        // POI lock.
        let candidates = self.poi_storage.lock().get_in_range(
            &|poi_type| poi_type == lightning_rod,
            center,
            LIGHTNING_ROD_SEARCH_RADIUS,
            OccupationStatus::Any,
        );
        candidates
            .into_iter()
            .map(|(rod_pos, _)| rod_pos)
            .filter(|rod_pos| {
                rod_pos.y()
                    == self.level_height_at(HeightmapType::WorldSurface, rod_pos.x(), rod_pos.z())
                        - 1
            })
            .min_by_key(|rod_pos| {
                let delta = rod_pos.0 - center.0;
                i64::from(delta.x).pow(2) + i64::from(delta.y).pow(2) + i64::from(delta.z).pow(2)
            })
            .map(|rod_pos| rod_pos.above())
    }
}

#[cfg(test)]
mod tests;
