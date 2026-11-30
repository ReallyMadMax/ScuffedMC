//! Level access backed by a live server level.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::dimension_type::DimensionTypeRef;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, WorldAabb};

use crate::chunk::light::LightLayer;
use crate::entity::{Entity, SharedEntity, entity_selector};
use crate::physics::{WorldCollisionProvider, has_collision};
use crate::player::Player;

use super::{DifficultyInstance, LevelAccessor, World};

/// Level access needed by spawn placement predicates and mob spawn initialization.
///
/// Implemented by the live world (`Arc<World>`) and by [`WorldGenRegion`](crate::worldgen::WorldGenRegion),
/// which delegates level-wide state to the server level behind it, as vanilla does.
///
/// Vanilla reads light, the dimension type, biomes and difficulty through `LevelReader` and
/// `LevelAccessor`, and entities through `EntityGetter`. Steel keeps them here because
/// its lightweight reader and accessor views (test levels, tree write preflight) have no
/// server level behind them.
pub trait ServerLevelAccessor: LevelAccessor {
    /// Returns the server level this accessor belongs to.
    fn get_level(&self) -> Arc<World>;

    /// Returns the level difficulty.
    fn difficulty(&self) -> Difficulty {
        World::difficulty(&self.get_level())
    }

    /// Returns the level's dimension type.
    fn dimension_type(&self) -> DimensionTypeRef {
        self.get_level().dimension_type
    }

    /// Vanilla `getWorldBorder().isWithinBounds(pos)`.
    fn is_block_within_world_border(&self, pos: BlockPos) -> bool {
        self.get_level().is_block_within_world_border(pos)
    }

    /// Returns the light of one layer at a position, without sky darkening.
    fn brightness(&self, layer: LightLayer, pos: BlockPos) -> u8 {
        self.get_level().light_value_at(layer, pos)
    }

    /// Vanilla `getBiome`: the fuzzed biome at a block, `None` for an unregistered biome id.
    fn biome_at(&self, pos: BlockPos) -> Option<BiomeRef>;

    /// Vanilla `getCurrentDifficultyAt`.
    fn current_difficulty_at(&self, pos: BlockPos) -> DifficultyInstance;

    /// Returns the nearest non-spectator player within `max_distance` of `position`
    /// (unbounded when negative), also skipping creative players when `filter_out_creative`.
    fn get_nearest_player(
        &self,
        position: DVec3,
        max_distance: f64,
        filter_out_creative: bool,
    ) -> Option<Arc<Player>>;

    /// Vanilla `isUnobstructed(entity)`: no other live, non-spectator entity that blocks
    /// building overlaps `entity`'s box.
    fn is_unobstructed(&self, entity: &dyn Entity) -> bool;

    /// Vanilla `noCollision(box)` without a source entity: no block collision shape and no
    /// collidable entity overlaps `aabb`.
    fn no_collision(&self, aabb: WorldAabb) -> bool;

    /// Vanilla `addFreshEntityWithPassengers`, returning whether the entity was added.
    fn add_fresh_entity_with_passengers(&self, entity: SharedEntity) -> bool;

    /// Vanilla `level instanceof ServerLevel`: false for a world-generation region.
    fn is_server_level(&self) -> bool {
        false
    }
}

impl ServerLevelAccessor for Arc<World> {
    fn get_level(&self) -> Arc<World> {
        Arc::clone(self)
    }

    fn is_server_level(&self) -> bool {
        true
    }

    fn biome_at(&self, pos: BlockPos) -> Option<BiomeRef> {
        World::biome_at(self, pos)
    }

    fn is_block_within_world_border(&self, pos: BlockPos) -> bool {
        World::is_block_within_world_border(self, pos)
    }

    fn current_difficulty_at(&self, pos: BlockPos) -> DifficultyInstance {
        self.get_current_difficulty_at(pos)
    }

    fn get_nearest_player(
        &self,
        position: DVec3,
        max_distance: f64,
        filter_out_creative: bool,
    ) -> Option<Arc<Player>> {
        self.nearest_player(position, max_distance, |player| {
            if filter_out_creative {
                entity_selector::no_creative_or_spectator(player)
            } else {
                !player.is_spectator()
            }
        })
    }

    fn is_unobstructed(&self, source: &dyn Entity) -> bool {
        !self.has_entity_in_aabb_matching(&source.bounding_box(), |entity| {
            entity.id() != source.id()
                && !entity.is_removed()
                && !entity.is_spectator()
                && entity.blocks_building()
                && !entity.is_passenger_of_same_vehicle(source)
        })
    }

    fn no_collision(&self, aabb: WorldAabb) -> bool {
        !has_collision(&WorldCollisionProvider::new(self), aabb)
    }

    fn add_fresh_entity_with_passengers(&self, entity: SharedEntity) -> bool {
        self.try_add_fresh_entity_with_passengers(entity).is_ok()
    }
}
