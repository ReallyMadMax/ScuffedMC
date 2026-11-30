//! Entity-type spawn placement dispatch.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityTypeRef, SpawnHeightmap, SpawnPlacementType};
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::vanilla_blocks;
use steel_utils::random::RandomSource;
use steel_utils::{BlockPos, BlockStateId, types::Difficulty};

use crate::behavior::{BLOCK_BEHAVIORS, BlockStateBehaviorExt as _};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::path::PathComputationType;
use crate::entity::ai::walk::WalkPathEvaluator;
use crate::entity::{ENTITIES, EntitySpawnReason};
use crate::fluid::get_fluid_state_from_block;
use crate::world::natural_spawner::NaturalSpawner;
use crate::world::{LevelReader, ServerLevelAccessor, is_redstone_conductor};

/// Vanilla `SpawnPlacements`.
///
/// Placement types and heightmaps are extracted per entity type. Predicates are each
/// entity's `SPAWN_RULE`, registered by `#[entity_behavior(spawn_rule)]`.
pub(crate) struct SpawnPlacements;

impl SpawnPlacements {
    /// Vanilla `getPlacementType`: where a mob of the type may spawn, unrestricted for types
    /// vanilla does not register.
    pub(crate) fn placement_type(entity_type: EntityTypeRef) -> SpawnPlacementType {
        entity_type
            .spawn_placement
            .map_or(SpawnPlacementType::NoRestrictions, |placement| {
                placement.placement_type
            })
    }

    /// Vanilla `getHeightmapType`: the heightmap chunk-generation spawning starts from.
    pub(crate) const fn heightmap_type(entity_type: EntityTypeRef) -> HeightmapType {
        let Some(placement) = entity_type.spawn_placement else {
            return HeightmapType::MotionBlockingNoLeaves;
        };
        match placement.heightmap {
            SpawnHeightmap::WorldSurfaceWg => HeightmapType::WorldSurfaceWg,
            SpawnHeightmap::WorldSurface => HeightmapType::WorldSurface,
            SpawnHeightmap::OceanFloorWg => HeightmapType::OceanFloorWg,
            SpawnHeightmap::OceanFloor => HeightmapType::OceanFloor,
            SpawnHeightmap::MotionBlocking => HeightmapType::MotionBlocking,
            SpawnHeightmap::MotionBlockingNoLeaves => HeightmapType::MotionBlockingNoLeaves,
        }
    }

    /// Vanilla `isSpawnPositionOk`: whether the type's placement type accepts `pos`.
    pub(crate) fn is_spawn_position_ok(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        pos: BlockPos,
    ) -> bool {
        match Self::placement_type(entity_type) {
            SpawnPlacementType::NoRestrictions => true,
            SpawnPlacementType::InWater => {
                let above = pos.above();
                level.is_block_within_world_border(pos)
                    && get_fluid_state_from_block(level.get_block_state(pos)).is_water()
                    && !is_redstone_conductor(level, level.get_block_state(above), above)
            }
            SpawnPlacementType::InLava => {
                level.is_block_within_world_border(pos)
                    && get_fluid_state_from_block(level.get_block_state(pos)).is_lava()
            }
            SpawnPlacementType::OnGround => {
                if !level.is_block_within_world_border(pos) {
                    return false;
                }
                let below = pos.below();
                let below_state = level.get_block_state(below);
                BLOCK_BEHAVIORS
                    .get_behavior(below_state.get_block())
                    .is_valid_spawn(below_state, level, below, entity_type)
                    && Self::is_valid_empty_spawn_block(level, pos, entity_type)
                    && Self::is_valid_empty_spawn_block(level, pos.above(), entity_type)
            }
        }
    }

    /// Vanilla `ON_GROUND.isValidEmptySpawnBlock`: the block at `pos` passes
    /// [`NaturalSpawner::is_valid_empty_spawn_block`].
    fn is_valid_empty_spawn_block(
        level: &dyn LevelReader,
        pos: BlockPos,
        entity_type: EntityTypeRef,
    ) -> bool {
        let state = level.get_block_state(pos);
        NaturalSpawner::is_valid_empty_spawn_block(
            level,
            pos,
            state,
            get_fluid_state_from_block(state),
            entity_type,
        )
    }

    /// Vanilla `SpawnPlacementType.adjustSpawnPosition`: moves an on-ground spawn down onto a
    /// block a land mob could walk through, such as snow.
    pub(crate) fn adjust_spawn_position(
        placement_type: SpawnPlacementType,
        level: &dyn LevelReader,
        candidate: BlockPos,
    ) -> BlockPos {
        if placement_type != SpawnPlacementType::OnGround {
            return candidate;
        }
        let below = candidate.below();
        if level
            .get_block_state(below)
            .is_pathfindable(PathComputationType::Land)
        {
            below
        } else {
            candidate
        }
    }

    /// Vanilla `EntityType.isBlockDangerous`: whether standing in `state` would hurt the type.
    pub(crate) fn is_block_dangerous(entity_type: EntityTypeRef, state: BlockStateId) -> bool {
        let block = state.get_block();
        if block.has_tag(&entity_type.immune_to) {
            return false;
        }
        if !entity_type.fire_immune && WalkPathEvaluator::is_burning_block(state) {
            return true;
        }
        block == &vanilla_blocks::WITHER_ROSE
            || block == &vanilla_blocks::SWEET_BERRY_BUSH
            || block == &vanilla_blocks::CACTUS
            || block == &vanilla_blocks::POWDER_SNOW
    }

    /// Refuses types not allowed in peaceful, then checks the type's placement predicate.
    pub(crate) fn check_spawn_rules(
        entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        if !entity_type.allowed_in_peaceful && level.difficulty() == Difficulty::Peaceful {
            return false;
        }

        ENTITIES
            .spawn_rule(entity_type)
            .is_none_or(|rule| rule(entity_type, level, spawn_reason, pos, random))
    }
}

#[cfg(test)]
mod tests;
