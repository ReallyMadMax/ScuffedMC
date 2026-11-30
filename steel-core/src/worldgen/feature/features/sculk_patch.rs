use super::super::prelude::*;
use super::super::runner::FeatureDecorationRunner;
use crate::behavior::blocks::{SculkBehaviour, SculkSpreader};

impl FeatureDecorationRunner {
    pub(in crate::worldgen::feature) fn place_sculk_patch_feature(
        region: &WorldGenRegion<'_>,
        random: &mut WorldgenRandom,
        config: &SculkPatchConfiguration,
        origin: BlockPos,
    ) -> bool {
        if !Self::can_sculk_spread_from(region, origin) {
            return false;
        }

        let mut spreader = SculkSpreader::create_world_gen_spreader();
        let total_rounds = config.spread_rounds + config.growth_rounds;
        for round in 0..total_rounds {
            for _ in 0..config.charge_count {
                spreader.add_cursors(origin, config.amount_per_charge);
            }

            let spread_veins = round < config.spread_rounds;
            for _ in 0..config.spread_attempts {
                spreader.update_cursors(region, origin, random, spread_veins);
            }

            spreader.clear();
        }

        true
    }

    fn can_sculk_spread_from(region: &WorldGenRegion<'_>, origin: BlockPos) -> bool {
        let start = region.block_state(origin);
        if <dyn SculkBehaviour>::of(start).is_some() {
            return true;
        }

        if !start.is_air()
            && (start.get_block() != &vanilla_blocks::WATER
                || !get_fluid_state_from_block(start).is_source())
        {
            return false;
        }

        Self::VANILLA_DIRECTION_VALUES.iter().any(|direction| {
            let pos = origin.relative(*direction);
            let state = region.block_state(pos);
            shapes::is_offset_shape_full_block(state.get_collision_shape_at(pos))
        })
    }
}
