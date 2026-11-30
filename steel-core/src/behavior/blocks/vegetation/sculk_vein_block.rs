use steel_macros::block_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{sound_events, vanilla_blocks, vanilla_fluids};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId};

use crate::behavior::block::{BlockBehavior, push_entities_up};
use crate::behavior::blocks::{
    ChargeCursor, MultifaceBlock, SculkBehaviour, SculkRandom, SculkSpreadLevel, SculkSpreader,
    multiface_face_property,
};
use crate::behavior::context::BlockPlaceContext;
use crate::world::{LevelAccessor, LevelReader, ScheduledTickAccess};

use super::BlockRef;
use super::multiface_block::{
    MultifaceSpreadPos, MultifaceSpreadType, MultifaceSpreader, multiface_spread_pos,
};

const PLACE_SCULK_SOUND_VOLUME: f32 = 1.0;
const PLACE_SCULK_SOUND_PITCH: f32 = 1.0;
/// Share of its charge a cursor keeps when its charge decays on a vein.
const VEIN_CHARGE_DECAY_FACTOR: f32 = 0.5;
/// Manhattan distance of a wrap-around spread target from its source.
const WRAP_AROUND_DISTANCE: i32 = 2;

/// Vanilla `SculkVeinBlock`: a multiface block that carries sculk charge and turns the
/// blocks it covers into sculk.
#[block_behavior]
pub struct SculkVeinBlock {
    block: BlockRef,
    multiface: MultifaceBlock,
}

impl SculkVeinBlock {
    /// Creates a new sculk vein block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self {
            block,
            multiface: MultifaceBlock::new(block),
        }
    }

    /// Grows a vein at `pos` on each of `faces` that can hold one, returning whether any
    /// face grew.
    #[must_use]
    pub fn regrow(
        level: &dyn LevelAccessor,
        pos: BlockPos,
        existing: BlockStateId,
        faces: &[Direction],
    ) -> bool {
        let mut has_at_least_one_face = false;
        let mut new_state = vanilla_blocks::SCULK_VEIN.default_state();
        for &face in faces {
            if MultifaceBlock::can_attach_to(level, pos, face) {
                new_state = new_state.set_value(multiface_face_property(face), true);
                has_at_least_one_face = true;
            }
        }
        if !has_at_least_one_face {
            return false;
        }

        if !existing.get_fluid_state().is_empty() {
            new_state = new_state.set_value(&BlockStateProperties::WATERLOGGED, true);
        }
        level.set_block_state(pos, new_state, UpdateFlags::UPDATE_ALL);
        true
    }

    /// Whether the vein at `pos` covers a block sculk could replace.
    #[must_use]
    pub fn has_substrate_access(
        level: &dyn LevelReader,
        state: BlockStateId,
        pos: BlockPos,
    ) -> bool {
        if state.get_block() != &vanilla_blocks::SCULK_VEIN {
            return false;
        }

        Direction::ALL.into_iter().any(|direction| {
            MultifaceBlock::has_face(state, direction)
                && level
                    .get_block_state(pos.relative(direction))
                    .get_block()
                    .has_tag(&BlockTag::SCULK_REPLACEABLE)
        })
    }

    fn attempt_place_sculk(
        &self,
        spreader: &SculkSpreader,
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        random: &mut dyn SculkRandom,
    ) -> bool {
        let state = level.get_block_state(pos);
        for support in random.all_shuffled_directions() {
            if !MultifaceBlock::has_face(state, support) {
                continue;
            }
            let support_pos = pos.relative(support);
            let support_state = level.get_block_state(support_pos);
            if !support_state
                .get_block()
                .has_tag(spreader.replaceable_blocks())
            {
                continue;
            }

            let default_sculk = vanilla_blocks::SCULK.default_state();
            level.set_block_state(support_pos, default_sculk, UpdateFlags::UPDATE_ALL);
            if let Some(world) = level.server_level() {
                push_entities_up(support_state, default_sculk, world, support_pos);
            }
            level.play_block_sound(
                &sound_events::BLOCK_SCULK_SPREAD,
                support_pos,
                PLACE_SCULK_SOUND_VOLUME,
                PLACE_SCULK_SOUND_PITCH,
                None,
            );
            SculkVeinSpreader::vein(self.block).spread_all(
                default_sculk,
                level,
                support_pos,
                spreader.is_world_generation(),
            );

            let skip = support.opposite();
            for direction in Direction::ALL {
                if direction == skip {
                    continue;
                }
                let vein_pos = support_pos.relative(direction);
                let possible_vein = level.get_block_state(vein_pos);
                if possible_vein.get_block() == self.block {
                    self.on_discharged(level, possible_vein, vein_pos, random);
                }
            }
            return true;
        }

        false
    }
}

impl SculkBehaviour for SculkVeinBlock {
    fn on_discharged(
        &self,
        level: &dyn SculkSpreadLevel,
        mut state: BlockStateId,
        pos: BlockPos,
        _random: &mut dyn SculkRandom,
    ) {
        if state.get_block() != self.block {
            return;
        }

        for direction in Direction::ALL {
            let side = multiface_face_property(direction);
            if state.get_value(side)
                && level.get_block_state(pos.relative(direction)).get_block()
                    == &vanilla_blocks::SCULK
            {
                state = state.set_value(side, false);
            }
        }
        if !MultifaceBlock::has_any_face(state) {
            state = if level.get_block_state(pos).get_fluid_state().is_empty() {
                vanilla_blocks::AIR.default_state()
            } else {
                vanilla_blocks::WATER.default_state()
            };
        }
        level.set_block_state(pos, state, UpdateFlags::UPDATE_ALL);
    }

    fn attempt_use_charge(
        &self,
        cursor: &ChargeCursor,
        level: &dyn SculkSpreadLevel,
        _origin: BlockPos,
        random: &mut dyn SculkRandom,
        spreader: &SculkSpreader,
        spread_veins: bool,
    ) -> i32 {
        if spread_veins && self.attempt_place_sculk(spreader, level, cursor.pos(), random) {
            cursor.charge() - 1
        } else if random.next_int(spreader.charge_decay_rate()) == 0 {
            (cursor.charge() as f32 * VEIN_CHARGE_DECAY_FACTOR).floor() as i32
        } else {
            cursor.charge()
        }
    }
}

impl BlockBehavior for SculkVeinBlock {
    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        neighbor_pos: BlockPos,
        neighbor_state: BlockStateId,
    ) -> BlockStateId {
        self.multiface
            .update_shape(state, world, pos, direction, neighbor_pos, neighbor_state)
    }

    fn can_survive(&self, state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        self.multiface.can_survive(state, world, pos)
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.multiface.get_state_for_placement(context)
    }

    fn can_be_replaced(&self, state: BlockStateId, context: &BlockPlaceContext<'_>) -> bool {
        self.multiface.can_be_replaced(state, context)
    }

    fn as_sculk_behaviour(&self) -> Option<&dyn SculkBehaviour> {
        Some(self)
    }
}

/// A vanilla `MultifaceSpreader` configured by `SculkVeinBlock.SculkVeinSpreaderConfig`.
#[derive(Clone, Copy)]
pub(crate) struct SculkVeinSpreader {
    block: BlockRef,
    spread_types: &'static [MultifaceSpreadType],
}

impl SculkVeinSpreader {
    /// Vanilla `SculkVeinBlock.getSpreader`, which spreads to every placement kind.
    pub(crate) const fn vein(block: BlockRef) -> Self {
        Self {
            block,
            spread_types: &MultifaceSpreader::SPREAD_TYPES,
        }
    }

    /// Vanilla `SculkVeinBlock.getSameSpaceSpreader`, which only adds faces in place.
    pub(crate) const fn same_space(block: BlockRef) -> Self {
        Self {
            block,
            spread_types: &[MultifaceSpreadType::SamePosition],
        }
    }

    /// Vanilla `MultifaceSpreader.spreadAll`: spreads from every face toward every
    /// direction, returning how many spreads succeeded.
    pub(crate) fn spread_all(
        self,
        state: BlockStateId,
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        post_process: bool,
    ) -> i64 {
        let mut spread_count = 0;
        for starting_face in Direction::ALL {
            if !Self::can_spread_from(state, starting_face) {
                continue;
            }
            for spread_direction in Direction::ALL {
                if self.spread_from_face_toward_direction(
                    state,
                    level,
                    pos,
                    starting_face,
                    spread_direction,
                    post_process,
                ) {
                    spread_count += 1;
                }
            }
        }
        spread_count
    }

    fn spread_from_face_toward_direction(
        self,
        state: BlockStateId,
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        starting_face: Direction,
        spread_direction: Direction,
        post_process: bool,
    ) -> bool {
        self.get_spread_from_face_toward_direction(
            state,
            level,
            pos,
            starting_face,
            spread_direction,
        )
        .is_some_and(|spread_pos| self.place_block(level, spread_pos, post_process))
    }

    fn get_spread_from_face_toward_direction(
        self,
        state: BlockStateId,
        level: &dyn LevelReader,
        pos: BlockPos,
        starting_face: Direction,
        spread_direction: Direction,
    ) -> Option<MultifaceSpreadPos> {
        if spread_direction.axis() == starting_face.axis() {
            return None;
        }
        if !Self::is_other_block_valid_as_source(state)
            && (!MultifaceBlock::has_face(state, starting_face)
                || MultifaceBlock::has_face(state, spread_direction))
        {
            return None;
        }

        self.spread_types.iter().find_map(|&spread_type| {
            let spread_pos =
                multiface_spread_pos(pos, spread_direction, starting_face, spread_type);
            self.can_spread_into(level, pos, spread_pos)
                .then_some(spread_pos)
        })
    }

    fn can_spread_into(
        self,
        level: &dyn LevelReader,
        source_pos: BlockPos,
        spread_pos: MultifaceSpreadPos,
    ) -> bool {
        let existing_state = level.get_block_state(spread_pos.pos);
        self.state_can_be_replaced(
            level,
            source_pos,
            spread_pos.pos,
            spread_pos.face,
            existing_state,
        ) && MultifaceBlock::is_valid_state_for_placement(
            self.block,
            level,
            existing_state,
            spread_pos.pos,
            spread_pos.face,
        )
    }

    fn state_can_be_replaced(
        self,
        level: &dyn LevelReader,
        source_pos: BlockPos,
        placement_pos: BlockPos,
        placement_direction: Direction,
        existing_state: BlockStateId,
    ) -> bool {
        let against = level
            .get_block_state(placement_pos.relative(placement_direction))
            .get_block();
        if against == &vanilla_blocks::SCULK
            || against == &vanilla_blocks::SCULK_CATALYST
            || against == &vanilla_blocks::MOVING_PISTON
        {
            return false;
        }

        if (source_pos.0 - placement_pos.0).abs().element_sum() == WRAP_AROUND_DISTANCE {
            let neighbour_pos = source_pos.relative(placement_direction.opposite());
            if level.is_face_sturdy(
                level.get_block_state(neighbour_pos),
                neighbour_pos,
                placement_direction,
            ) {
                return false;
            }
        }

        let fluid_state = existing_state.get_fluid_state();
        if !fluid_state.is_empty() && fluid_state.fluid_id != &vanilla_fluids::WATER {
            return false;
        }
        if existing_state.get_block().has_tag(&BlockTag::FIRE) {
            return false;
        }
        existing_state.is_replaceable() || self.default_state_can_be_replaced(existing_state)
    }

    /// Vanilla `MultifaceSpreader.DefaultSpreaderConfig.stateCanBeReplaced`.
    fn default_state_can_be_replaced(self, existing_state: BlockStateId) -> bool {
        existing_state.is_air()
            || existing_state.get_block() == self.block
            || (existing_state.get_block() == &vanilla_blocks::WATER
                && existing_state.get_fluid_state().is_source())
    }

    /// Vanilla `SpreadConfig.placeBlock`.
    fn place_block(
        self,
        level: &dyn SculkSpreadLevel,
        spread_pos: MultifaceSpreadPos,
        post_process: bool,
    ) -> bool {
        let old_state = level.get_block_state(spread_pos.pos);
        let Some(spread_state) = MultifaceBlock::get_state_for_placement_with_dir(
            self.block,
            old_state,
            level,
            spread_pos.pos,
            spread_pos.face,
        ) else {
            return false;
        };

        if post_process {
            level.mark_pos_for_postprocessing(spread_pos.pos);
        }
        level.set_block_state(spread_pos.pos, spread_state, UpdateFlags::UPDATE_CLIENTS)
    }

    fn can_spread_from(state: BlockStateId, face: Direction) -> bool {
        Self::is_other_block_valid_as_source(state) || MultifaceBlock::has_face(state, face)
    }

    fn is_other_block_valid_as_source(state: BlockStateId) -> bool {
        state.get_block() != &vanilla_blocks::SCULK_VEIN
    }
}
