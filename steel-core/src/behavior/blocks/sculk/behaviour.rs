//! The `SculkBehaviour` block capability and the level and random surfaces it runs on.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{vanilla_blocks, vanilla_fluids};
use steel_utils::random::Random;
use steel_utils::{BlockPos, BlockStateId, Direction};

use super::spreader::{ChargeCursor, SculkSpreader};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::{SculkVeinBlock, SculkVeinSpreader};
use crate::world::{LevelAccessor, World};
use crate::worldgen::region::WorldGenRegion;

/// The level sculk spreads in: vanilla's `LevelAccessor`, plus the hooks the spreader
/// reaches past it.
pub trait SculkSpreadLevel: LevelAccessor {
    /// Returns the live world when this level is one, as vanilla's
    /// `level instanceof ServerLevel`.
    ///
    /// Charge particles, entity pushes, and the block-ticking check only happen there.
    /// Worldgen regions have none of them, as vanilla's `WorldGenRegion` drops level
    /// events and holds no entities.
    fn server_level(&self) -> Option<&Arc<World>>;

    /// Vanilla `level.getChunk(pos).markPosForPostProcessing(pos)`.
    fn mark_pos_for_postprocessing(&self, pos: BlockPos);
}

impl SculkSpreadLevel for Arc<World> {
    fn server_level(&self) -> Option<&Arc<World>> {
        Some(self)
    }

    // TODO: mark live chunks once they keep post-processing positions. Only a worldgen
    // spreader marks them, and Steel runs that in worldgen regions only.
    fn mark_pos_for_postprocessing(&self, _pos: BlockPos) {}
}

impl SculkSpreadLevel for WorldGenRegion<'_> {
    fn server_level(&self) -> Option<&Arc<World>> {
        None
    }

    fn mark_pos_for_postprocessing(&self, pos: BlockPos) {
        WorldGenRegion::mark_pos_for_postprocessing(self, pos);
    }
}

/// The vanilla `RandomSource` calls a [`SculkBehaviour`] makes.
///
/// [`Random`] is not dyn-compatible, but block capabilities must be, so sculk behaviors take
/// this instead. Every [`Random`] implements it.
pub trait SculkRandom {
    /// Vanilla `RandomSource.nextInt(bound)`.
    fn next_int(&mut self, bound: i32) -> i32;

    /// Vanilla `Direction.allShuffled(random)`.
    fn all_shuffled_directions(&mut self) -> [Direction; 6];
}

impl<R: Random> SculkRandom for R {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.next_i32_bounded(bound)
    }

    fn all_shuffled_directions(&mut self) -> [Direction; 6] {
        let mut directions = Direction::ALL;
        self.shuffle(&mut directions);
        directions
    }
}

/// Vanilla `SculkBehaviour`: how a block takes part in sculk spreading.
///
/// Blocks expose it through `BlockBehavior::as_sculk_behaviour`; charge cursors on any
/// other block use [`DefaultSculkBehaviour`].
pub trait SculkBehaviour: Send + Sync {
    /// Ticks a charge cursor waits before its next update on this block.
    fn sculk_spread_delay(&self) -> i32 {
        ChargeCursor::SPREAD_DELAY_TICKS
    }

    /// Called when a cursor runs out of charge on this block or moves off it.
    #[expect(
        unused_variables,
        reason = "default trait implementation does nothing on discharge"
    )]
    fn on_discharged(
        &self,
        level: &dyn SculkSpreadLevel,
        state: BlockStateId,
        pos: BlockPos,
        random: &mut dyn SculkRandom,
    ) {
    }

    /// Grows sculk veins around `pos`, returning whether any grew.
    #[expect(
        unused_variables,
        reason = "default trait implementation spreads from the existing faces"
    )]
    fn attempt_spread_vein(
        &self,
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        state: BlockStateId,
        facings: Option<&[Direction]>,
        post_process: bool,
    ) -> bool {
        SculkVeinSpreader::vein(&vanilla_blocks::SCULK_VEIN).spread_all(
            state,
            level,
            pos,
            post_process,
        ) > 0
    }

    /// Whether a successful vein spread may replace this block, so the cursor reads the
    /// block again afterwards.
    fn can_change_block_state_on_spread(&self) -> bool {
        true
    }

    /// Returns the cursor's decay delay after it updates on this block.
    #[expect(
        unused_variables,
        reason = "default trait implementation resets the delay"
    )]
    fn update_decay_delay(&self, age: i32) -> i32 {
        ChargeCursor::MAX_CURSOR_DECAY_DELAY
    }

    /// Spends charge from `cursor` on this block, returning the charge left.
    fn attempt_use_charge(
        &self,
        cursor: &ChargeCursor,
        level: &dyn SculkSpreadLevel,
        origin: BlockPos,
        random: &mut dyn SculkRandom,
        spreader: &SculkSpreader,
        spread_veins: bool,
    ) -> i32;
}

impl dyn SculkBehaviour {
    /// Returns the behaviour of `state`'s block, as vanilla's
    /// `state.getBlock() instanceof SculkBehaviour`.
    #[must_use]
    pub fn of(state: BlockStateId) -> Option<&'static dyn SculkBehaviour> {
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_sculk_behaviour()
    }
}

/// Vanilla `SculkBehaviour.DEFAULT`: how charge moves across blocks that are not sculk.
pub struct DefaultSculkBehaviour;

impl SculkBehaviour for DefaultSculkBehaviour {
    fn attempt_spread_vein(
        &self,
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        state: BlockStateId,
        facings: Option<&[Direction]>,
        post_process: bool,
    ) -> bool {
        let vein = &vanilla_blocks::SCULK_VEIN;
        let Some(facings) = facings else {
            return SculkVeinSpreader::same_space(vein).spread_all(
                level.get_block_state(pos),
                level,
                pos,
                post_process,
            ) > 0;
        };
        if facings.is_empty() {
            return SculkVeinSpreader::vein(vein).spread_all(state, level, pos, post_process) > 0;
        }

        if !state.is_air() && state.get_fluid_state().fluid_id != &vanilla_fluids::WATER {
            return false;
        }
        SculkVeinBlock::regrow(level, pos, state, facings)
    }

    fn update_decay_delay(&self, age: i32) -> i32 {
        (age - 1).max(0)
    }

    fn attempt_use_charge(
        &self,
        cursor: &ChargeCursor,
        _level: &dyn SculkSpreadLevel,
        _origin: BlockPos,
        _random: &mut dyn SculkRandom,
        _spreader: &SculkSpreader,
        _spread_veins: bool,
    ) -> i32 {
        if cursor.decay_delay() > 0 {
            cursor.charge()
        } else {
            0
        }
    }
}
