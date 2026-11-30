//! Server-side checks for spawner `SpawnData` rules.

use steel_registry::spawn_data::CustomSpawnRules;
use steel_utils::BlockPos;

use crate::chunk::light::LightLayer;
use crate::world::World;

/// Vanilla `CustomSpawnRules.isValidPosition`, which reads the server level's light.
pub trait CustomSpawnRulesExt {
    /// Returns whether the world lighting at `pos` satisfies this rule.
    fn is_valid_position(&self, world: &World, pos: BlockPos) -> bool;
}

impl CustomSpawnRulesExt for CustomSpawnRules {
    fn is_valid_position(&self, world: &World, pos: BlockPos) -> bool {
        self.block_light_limit
            .contains(world.light_value_at(LightLayer::Block, pos))
            && self
                .sky_light_limit
                .contains(world.effective_sky_brightness(pos))
    }
}
