//! Vanilla `SculkBlock`.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_blocks, vanilla_fluids};
use steel_utils::types::UpdateFlags;
use steel_utils::value_providers::IntProvider;
use steel_utils::{BlockPos, BlockStateId};

use super::behaviour::{SculkBehaviour, SculkRandom, SculkSpreadLevel};
use super::spreader::{ChargeCursor, SculkSpreader};
use crate::behavior::{BlockBehavior, BlockPlaceContext, try_drop_experience};
use crate::world::{LevelReader, World};

const GROWTH_SOUND_VOLUME: f32 = 1.0;
const GROWTH_SOUND_PITCH: f32 = 1.0;
/// Height above the sculk of the box searched for growth inhibitors.
const GROWTH_INHIBITOR_HEIGHT: i32 = 2;
/// Most growth inhibitors near a sculk block that still let it grow.
const MAX_NEARBY_GROWTH_INHIBITORS: usize = 2;

/// Vanilla `SculkBlock`: spends charge to grow sculk sensors and shriekers.
#[block_behavior]
pub struct SculkBlock {
    block: BlockRef,
    #[json_arg(int_provider, json = "xp_range")]
    experience: IntProvider,
}

impl SculkBlock {
    /// Horizontal radius searched for sculk growths that keep sculk from growing more.
    pub const GROWTH_INHIBITOR_RANGE: i32 = 4;

    /// Creates the sculk block behavior with its extracted experience provider.
    #[must_use]
    pub const fn new(block: BlockRef, experience: IntProvider) -> Self {
        Self { block, experience }
    }

    /// The share of `charge` lost decaying at `pos`, growing with the distance past the
    /// no-growth radius.
    fn get_decay_penalty(
        spreader: &SculkSpreader,
        pos: BlockPos,
        origin: BlockPos,
        charge: i32,
    ) -> i32 {
        let no_growth_radius = spreader.no_growth_radius();
        let delta = (pos.0 - origin.0).as_dvec3();
        let outer_distance = delta.length() as f32 - no_growth_radius as f32;
        let outer_distance_squared = outer_distance * outer_distance;
        let max_reach = SculkSpreader::MAX_GROWTH_RATE_RADIUS - no_growth_radius;
        let max_reach_squared = max_reach * max_reach;
        let distance_factor = (outer_distance_squared / max_reach_squared as f32).min(1.0);
        1.max((charge as f32 * distance_factor * SculkSpreader::MAX_DECAY_FACTOR) as i32)
    }

    fn get_random_growth_state(
        level: &dyn LevelReader,
        pos: BlockPos,
        random: &mut dyn SculkRandom,
        is_world_gen: bool,
    ) -> BlockStateId {
        let state = if random.next_int(SculkSpreader::SHRIEKER_PLACEMENT_RATE) == 0 {
            vanilla_blocks::SCULK_SHRIEKER
                .default_state()
                .set_value(&BlockStateProperties::CAN_SUMMON, is_world_gen)
        } else {
            vanilla_blocks::SCULK_SENSOR.default_state()
        };

        if state
            .try_get_value(&BlockStateProperties::WATERLOGGED)
            .is_some()
            && !level.get_block_state(pos).get_fluid_state().is_empty()
        {
            state.set_value(&BlockStateProperties::WATERLOGGED, true)
        } else {
            state
        }
    }

    fn can_place_growth(level: &dyn LevelReader, pos: BlockPos) -> bool {
        let state_above = level.get_block_state(pos.above());
        if !state_above.is_air()
            && (state_above.get_block() != &vanilla_blocks::WATER
                || state_above.get_fluid_state().fluid_id != &vanilla_fluids::WATER)
        {
            return false;
        }

        let range = Self::GROWTH_INHIBITOR_RANGE;
        BlockPos::between_closed(
            pos.offset(-range, 0, -range),
            pos.offset(range, GROWTH_INHIBITOR_HEIGHT, range),
        )
        .filter(|&nearby| {
            level
                .get_block_state(nearby)
                .get_block()
                .has_tag(&BlockTag::SCULK_GROWTH_INHIBITORS)
        })
        .nth(MAX_NEARBY_GROWTH_INHIBITORS)
        .is_none()
    }
}

impl SculkBehaviour for SculkBlock {
    fn attempt_use_charge(
        &self,
        cursor: &ChargeCursor,
        level: &dyn SculkSpreadLevel,
        origin: BlockPos,
        random: &mut dyn SculkRandom,
        spreader: &SculkSpreader,
        _spread_veins: bool,
    ) -> i32 {
        let charge = cursor.charge();
        if charge == 0 || random.next_int(spreader.charge_decay_rate()) != 0 {
            return charge;
        }

        let charge_pos = cursor.pos();
        let is_close_to_catalyst =
            charge_pos.closer_than(origin, f64::from(spreader.no_growth_radius()));
        if !is_close_to_catalyst && Self::can_place_growth(level, charge_pos) {
            let xp_per_growth_spawn = spreader.growth_spawn_cost();
            if random.next_int(xp_per_growth_spawn) < charge {
                let growth_placement = charge_pos.above();
                let growth_state = Self::get_random_growth_state(
                    level,
                    growth_placement,
                    random,
                    spreader.is_world_generation(),
                );
                level.set_block_state(growth_placement, growth_state, UpdateFlags::UPDATE_ALL);
                level.play_block_sound(
                    growth_state.get_block().config.sound_type.place_sound,
                    charge_pos,
                    GROWTH_SOUND_VOLUME,
                    GROWTH_SOUND_PITCH,
                    None,
                );
            }
            return 0.max(charge - xp_per_growth_spawn);
        }

        if random.next_int(spreader.additional_decay_rate()) != 0 {
            charge
        } else if is_close_to_catalyst {
            charge - 1
        } else {
            charge - Self::get_decay_penalty(spreader, charge_pos, origin, charge)
        }
    }

    fn can_change_block_state_on_spread(&self) -> bool {
        false
    }
}

impl BlockBehavior for SculkBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn spawn_after_break(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        tool: &ItemStack,
        drop_experience: bool,
    ) {
        if drop_experience {
            try_drop_experience(world, pos, tool, &self.experience);
        }
    }

    fn as_sculk_behaviour(&self) -> Option<&dyn SculkBehaviour> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::init_vanilla_registry;
    use steel_utils::Direction;

    use super::*;
    use crate::test_support::TestLevel;

    /// Always draws `0`, which picks a shrieker growth.
    struct ShriekerRandom;

    impl SculkRandom for ShriekerRandom {
        fn next_int(&mut self, _bound: i32) -> i32 {
            0
        }

        fn all_shuffled_directions(&mut self) -> [Direction; 6] {
            Direction::ALL
        }
    }

    #[test]
    fn only_worldgen_shriekers_can_summon() {
        init_vanilla_registry();
        let level = TestLevel::default();

        for is_world_gen in [false, true] {
            let growth = SculkBlock::get_random_growth_state(
                &level,
                BlockPos::ZERO,
                &mut ShriekerRandom,
                is_world_gen,
            );
            assert_eq!(growth.get_block(), &vanilla_blocks::SCULK_SHRIEKER);
            assert_eq!(
                growth.get_value(&BlockStateProperties::CAN_SUMMON),
                is_world_gen
            );
        }
    }
}
