//! Vanilla `SideChainPartBlock`: blocks that link sideways into short rows.

use std::collections::VecDeque;

use rustc_hash::FxHashMap;
use steel_registry::blocks::properties::{Direction, SideChainPart};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId};

use crate::world::LevelAccessor;

/// A block whose state links it to same-facing neighbors on its left and right.
pub(super) trait SideChainPartBlock {
    /// Longest row the blocks may form.
    const MAX_CHAIN_LENGTH: usize;

    fn side_chain_part(&self, state: BlockStateId) -> SideChainPart;

    fn set_side_chain_part(&self, state: BlockStateId, part: SideChainPart) -> BlockStateId;

    fn facing(&self, state: BlockStateId) -> Direction;

    fn is_connectable(&self, state: BlockStateId) -> bool;

    /// Vanilla `getAllBlocksConnectedTo`: the row through `pos`, ordered left to right.
    fn all_blocks_connected_to(&self, level: &dyn LevelAccessor, pos: BlockPos) -> Vec<BlockPos>
    where
        Self: Sized,
    {
        let state = level.get_block_state(pos);
        if !self.is_connectable(state) {
            return Vec::new();
        }

        let mut neighbors = Neighbors::new(self, level, self.facing(state), pos);
        let mut results = VecDeque::from([pos]);
        add_blocks_connecting_towards(
            &mut neighbors,
            Side::Left,
            SideChainPart::Left,
            |pos| results.push_front(pos),
            Self::MAX_CHAIN_LENGTH,
        );
        add_blocks_connecting_towards(
            &mut neighbors,
            Side::Right,
            SideChainPart::Right,
            |pos| results.push_back(pos),
            Self::MAX_CHAIN_LENGTH,
        );
        results.into()
    }

    fn update_neighbors_after_powering_down(
        &self,
        level: &dyn LevelAccessor,
        pos: BlockPos,
        state: BlockStateId,
    ) where
        Self: Sized,
    {
        let mut neighbors = Neighbors::new(self, level, self.facing(state), pos);
        let left = neighbors.get(Side::Left, 1);
        neighbors.relink(left, SideChainPart::when_disconnected_from_the_right);
        let right = neighbors.get(Side::Right, 1);
        neighbors.relink(right, SideChainPart::when_disconnected_from_the_left);
    }

    fn update_self_and_neighbors_on_powering_up(
        &self,
        level: &dyn LevelAccessor,
        pos: BlockPos,
        state: BlockStateId,
        old_state: BlockStateId,
    ) where
        Self: Sized,
    {
        if !self.is_connectable(state) || self.is_being_updated_by_neighbor(state, old_state) {
            return;
        }

        let mut neighbors = Neighbors::new(self, level, self.facing(state), pos);
        let left = neighbors.get(Side::Left, 1);
        let right = neighbors.get(Side::Right, 1);
        let existing_chain_on_the_left = if left.is_connectable() {
            self.all_blocks_connected_to(level, left.pos()).len()
        } else {
            0
        };
        let existing_chain_on_the_right = if right.is_connectable() {
            self.all_blocks_connected_to(level, right.pos()).len()
        } else {
            0
        };

        let mut new_part_for_self = SideChainPart::Unconnected;
        let mut current_chain_length = 1;
        if can_connect(
            existing_chain_on_the_left,
            current_chain_length,
            Self::MAX_CHAIN_LENGTH,
        ) {
            new_part_for_self = new_part_for_self.when_connected_to_the_left();
            neighbors.relink(left, SideChainPart::when_connected_to_the_right);
            current_chain_length += existing_chain_on_the_left;
        }
        if can_connect(
            existing_chain_on_the_right,
            current_chain_length,
            Self::MAX_CHAIN_LENGTH,
        ) {
            new_part_for_self = new_part_for_self.when_connected_to_the_right();
            neighbors.relink(right, SideChainPart::when_connected_to_the_left);
        }
        set_part(self, level, pos, new_part_for_self);
    }

    /// Vanilla `isBeingUpdatedByNeighbor`.
    fn is_being_updated_by_neighbor(&self, state: BlockStateId, old_state: BlockStateId) -> bool {
        let is_getting_connected = self.side_chain_part(state).is_connected();
        let has_been_connected_before =
            self.is_connectable(old_state) && self.side_chain_part(old_state).is_connected();
        is_getting_connected || has_been_connected_before
    }
}

const fn can_connect(
    new_blocks_to_connect_to: usize,
    current_chain_length: usize,
    max: usize,
) -> bool {
    new_blocks_to_connect_to > 0 && current_chain_length + new_blocks_to_connect_to <= max
}

fn add_blocks_connecting_towards<B: SideChainPartBlock>(
    neighbors: &mut Neighbors<'_, B>,
    side: Side,
    end_part: SideChainPart,
    mut accumulator: impl FnMut(BlockPos),
    max_chain_length: usize,
) {
    for steps in 1..max_chain_length {
        let neighbor = neighbors.get(side, steps as i32);
        if neighbor.connects_towards(end_part) {
            accumulator(neighbor.pos());
        }
        if neighbor.is_unconnectable_or_chain_end() {
            break;
        }
    }
}

fn set_part<B: SideChainPartBlock>(
    block: &B,
    level: &dyn LevelAccessor,
    pos: BlockPos,
    new_part: SideChainPart,
) {
    let state = level.get_block_state(pos);
    if block.side_chain_part(state) != new_part {
        level.set_block_state(
            pos,
            block.set_side_chain_part(state, new_part),
            UpdateFlags::UPDATE_ALL,
        );
    }
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
}

/// A position beside the chain, with its part as first observed.
#[derive(Clone, Copy)]
enum Neighbor {
    Empty(BlockPos),
    SideChain { pos: BlockPos, part: SideChainPart },
}

impl Neighbor {
    const fn pos(self) -> BlockPos {
        match self {
            Self::Empty(pos) | Self::SideChain { pos, .. } => pos,
        }
    }

    const fn is_connectable(self) -> bool {
        matches!(self, Self::SideChain { .. })
    }

    const fn is_unconnectable_or_chain_end(self) -> bool {
        match self {
            Self::Empty(_) => true,
            Self::SideChain { part, .. } => part.is_chain_end(),
        }
    }

    const fn connects_towards(self, end_part: SideChainPart) -> bool {
        match self {
            Self::Empty(_) => false,
            Self::SideChain { part, .. } => part.is_connection_towards(end_part),
        }
    }
}

/// Vanilla `SideChainPartBlock.Neighbors`, caching each neighbor by position.
struct Neighbors<'a, B> {
    block: &'a B,
    level: &'a dyn LevelAccessor,
    facing: Direction,
    center: BlockPos,
    cache: FxHashMap<BlockPos, Neighbor>,
}

impl<'a, B: SideChainPartBlock> Neighbors<'a, B> {
    fn new(
        block: &'a B,
        level: &'a dyn LevelAccessor,
        facing: Direction,
        center: BlockPos,
    ) -> Self {
        Self {
            block,
            level,
            facing,
            center,
            cache: FxHashMap::default(),
        }
    }

    fn get(&mut self, side: Side, steps: i32) -> Neighbor {
        let direction = match side {
            Side::Left => self.facing.rotate_y_clockwise(),
            Side::Right => self.facing.rotate_y_counter_clockwise(),
        };
        let pos = self.center.relative_n(direction, steps);
        *self.cache.entry(pos).or_insert_with(|| {
            let state = self.level.get_block_state(pos);
            if self.block.is_connectable(state) && self.block.facing(state) == self.facing {
                Neighbor::SideChain {
                    pos,
                    part: self.block.side_chain_part(state),
                }
            } else {
                Neighbor::Empty(pos)
            }
        })
    }

    /// Applies `transition` to a linkable neighbor's observed part.
    fn relink(&self, neighbor: Neighbor, transition: fn(SideChainPart) -> SideChainPart) {
        if let Neighbor::SideChain { pos, part } = neighbor {
            set_part(self.block, self.level, pos, transition(part));
        }
    }
}
