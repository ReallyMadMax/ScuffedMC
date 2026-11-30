//! Vanilla `NaturalSpawner.spawnMobsForChunkGeneration`: the creatures a new chunk starts with.

use std::sync::Arc;

use glam::DVec3;
use steel_math::DEGREE_360;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::vanilla_game_rules::SPAWN_MOBS;
use steel_utils::random::{Random, RandomSource};
use steel_utils::{BlockPos, ChunkPos, SectionPos};

use super::{CHUNK_WIDTH, NaturalSpawner};
use crate::entity::{ENTITIES, EntitySpawnReason, SpawnPlacements, create_entity_instance};
use crate::world::{ServerLevelAccessor, environment};

/// Tries each creature of a group gets at a spot before it is given up.
const SPAWN_ATTEMPTS_PER_MOB: i32 = 4;
/// Each failed try moves `nextInt(SPAWN_STEP_BOUND) - nextInt(SPAWN_STEP_BOUND)` per axis.
const SPAWN_STEP_BOUND: i32 = 5;

impl NaturalSpawner {
    /// Vanilla `spawnMobsForChunkGeneration`: while a roll stays under the biome's creature
    /// probability, places a group of one weighted creature entry in `chunk`.
    ///
    /// `random` is the chunk's decoration random; spawn rules draw from `level_random`, the
    /// region's own random (vanilla `level.getRandom()`).
    ///
    /// Steel skips types it has not implemented, where vanilla would create the mob.
    pub(crate) fn spawn_mobs_for_chunk_generation(
        level: &dyn ServerLevelAccessor,
        level_random: &mut RandomSource,
        source_pos: BlockPos,
        chunk: ChunkPos,
        random: &mut impl Random,
    ) {
        if !level.get_level().get_game_rule(&SPAWN_MOBS) {
            return;
        }
        let biome = level.biome_at(source_pos);
        let mobs = environment::natural_mob_spawns(biome).get_mobs_to_spawn(MobCategory::Creature);
        if mobs.is_empty() {
            return;
        }
        let creature_probability = environment::creature_world_gen_spawn_probability(biome);
        let xo = SectionPos::section_to_block_coord(chunk.0.x, 0);
        let zo = SectionPos::section_to_block_coord(chunk.0.y, 0);

        while random.next_f32() < creature_probability {
            let Some(spawner_data) = mobs.get_random(random) else {
                continue;
            };
            let entity_type = spawner_data.entity_type;
            let count = spawner_data.count.sample(random);
            let mut group_data = None;
            let mut x = xo + random.next_i32_bounded(CHUNK_WIDTH);
            let mut z = zo + random.next_i32_bounded(CHUNK_WIDTH);
            let start_x = x;
            let start_z = z;

            for _ in 0..count {
                let mut success = false;
                let mut attempts = 0;
                while !success && attempts < SPAWN_ATTEMPTS_PER_MOB {
                    attempts += 1;
                    let pos = Self::get_top_non_colliding_pos(level, entity_type, x, z);
                    if entity_type.summonable
                        && ENTITIES.has_factory(entity_type)
                        && SpawnPlacements::is_spawn_position_ok(entity_type, level, pos)
                    {
                        let width = f64::from(entity_type.dimensions.width);
                        let fx = clamp(
                            f64::from(x),
                            f64::from(xo) + width,
                            f64::from(xo) + f64::from(CHUNK_WIDTH) - width,
                        );
                        let fz = clamp(
                            f64::from(z),
                            f64::from(zo) + width,
                            f64::from(zo) + f64::from(CHUNK_WIDTH) - width,
                        );
                        let y = f64::from(pos.y());
                        // Vanilla's `continue` here skips the move below, retrying the spot.
                        if !level.no_collision(entity_type.spawn_aabb(fx, y, fz))
                            || !SpawnPlacements::check_spawn_rules(
                                entity_type,
                                level,
                                EntitySpawnReason::ChunkGeneration,
                                BlockPos::containing(fx, y, fz),
                                level_random,
                            )
                        {
                            continue;
                        }
                        let Ok(entity) = create_entity_instance(
                            &level.get_level(),
                            entity_type,
                            DVec3::new(fx, y, fz),
                        ) else {
                            continue;
                        };
                        entity.set_rotation((random.next_f32() * DEGREE_360, 0.0));
                        entity.base().set_old_rotation_to_current();
                        if let Some(mob) = entity.as_mob()
                            && mob.check_spawn_rules(level, EntitySpawnReason::ChunkGeneration)
                            && mob.check_spawn_obstruction(level)
                        {
                            group_data = mob.finalize_spawn(
                                level,
                                level.current_difficulty_at(mob.block_position()),
                                EntitySpawnReason::ChunkGeneration,
                                group_data,
                            );
                            level.add_fresh_entity_with_passengers(Arc::clone(&entity));
                            success = true;
                        }
                    }

                    x += random.next_i32_bounded(SPAWN_STEP_BOUND)
                        - random.next_i32_bounded(SPAWN_STEP_BOUND);
                    z += random.next_i32_bounded(SPAWN_STEP_BOUND)
                        - random.next_i32_bounded(SPAWN_STEP_BOUND);
                    while x < xo || x >= xo + CHUNK_WIDTH || z < zo || z >= zo + CHUNK_WIDTH {
                        x = start_x + random.next_i32_bounded(SPAWN_STEP_BOUND)
                            - random.next_i32_bounded(SPAWN_STEP_BOUND);
                        z = start_z + random.next_i32_bounded(SPAWN_STEP_BOUND)
                            - random.next_i32_bounded(SPAWN_STEP_BOUND);
                    }
                }
            }
        }
    }

    /// Vanilla `getTopNonCollidingPos`: the first empty block above the type's heightmap,
    /// below the ceiling in dimensions with one, adjusted for the type's placement.
    pub(crate) fn get_top_non_colliding_pos(
        level: &dyn ServerLevelAccessor,
        entity_type: EntityTypeRef,
        x: i32,
        z: i32,
    ) -> BlockPos {
        let level_height = level.height_at(SpawnPlacements::heightmap_type(entity_type), x, z);
        let mut pos = BlockPos::new(x, level_height, z);
        if level.dimension_type().has_ceiling {
            loop {
                pos = pos.below();
                if level.get_block_state(pos).is_air() {
                    break;
                }
            }
            loop {
                pos = pos.below();
                if !level.get_block_state(pos).is_air() || pos.y() <= level.min_y() {
                    break;
                }
            }
        }
        SpawnPlacements::adjust_spawn_position(
            SpawnPlacements::placement_type(entity_type),
            level,
            pos,
        )
    }
}

/// Vanilla `Mth.clamp(double, double, double)`: `min` wins over `max` when they cross.
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value < min { min } else { value.min(max) }
}
