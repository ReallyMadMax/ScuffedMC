//! Multi-block structures matched in any orientation (vanilla
//! `world/level/block/state/pattern`), such as the golem and wither bodies.

#[cfg(test)]
mod tests;

pub mod block_in_world;
mod builder;

pub use block_in_world::{BlockCache, BlockInWorld};
pub use builder::BlockPatternBuilder;
use std::sync::Arc;

use glam::IVec3;
use steel_utils::{BlockPos, Direction};

use crate::world::LevelReader;

/// A predicate one pattern cell tests its block against.
pub type BlockInWorldPredicate = Arc<dyn Fn(&BlockInWorld<'_>) -> bool + Send + Sync>;

/// A three-dimensional block layout of per-cell predicates (vanilla `BlockPattern`).
///
/// Cells are indexed `[aisle][row][column]`: aisles go forwards, rows go down and
/// columns go right, relative to the orientation a match is found in.
pub struct BlockPattern {
    pattern: Vec<Vec<Vec<BlockInWorldPredicate>>>,
    depth: i32,
    height: i32,
    width: i32,
}

impl BlockPattern {
    /// A pattern from `[aisle][row][column]` predicates.
    #[must_use]
    pub fn new(pattern: Vec<Vec<Vec<BlockInWorldPredicate>>>) -> Self {
        let depth = pattern.len();
        let height = pattern.first().map_or(0, Vec::len);
        let width = pattern
            .first()
            .and_then(|aisle| aisle.first())
            .map_or(0, Vec::len);
        Self {
            pattern,
            depth: depth as i32,
            height: height as i32,
            width: width as i32,
        }
    }

    /// Aisles, along `forwards`.
    #[must_use]
    pub const fn depth(&self) -> i32 {
        self.depth
    }

    /// Rows, against `up`.
    #[must_use]
    pub const fn height(&self) -> i32 {
        self.height
    }

    /// Columns, to the right.
    #[must_use]
    pub const fn width(&self) -> i32 {
        self.width
    }

    /// Matches the pattern with its front top left corner at `origin` in one
    /// orientation, reading the level through a fresh cache.
    #[must_use]
    pub fn matches<'a>(
        &self,
        level: &'a dyn LevelReader,
        origin: BlockPos,
        forwards: Direction,
        up: Direction,
    ) -> Option<BlockPatternMatch<'a>> {
        let cache = BlockCache::new(level, false);
        self.matches_cached(origin, forwards, up, &cache)
            .then(|| self.create_match(origin, forwards, up, cache))
    }

    fn matches_cached(
        &self,
        origin: BlockPos,
        forwards: Direction,
        up: Direction,
        cache: &BlockCache<'_>,
    ) -> bool {
        for x in 0..self.width {
            for y in 0..self.height {
                for z in 0..self.depth {
                    let block =
                        cache.get(Self::translate_and_rotate(origin, forwards, up, x, y, z));
                    if !(self.pattern[z as usize][y as usize][x as usize])(&block) {
                        return false;
                    }
                }
            }
        }
        true
    }

    const fn create_match<'a>(
        &self,
        origin: BlockPos,
        forwards: Direction,
        up: Direction,
        cache: BlockCache<'a>,
    ) -> BlockPatternMatch<'a> {
        BlockPatternMatch {
            front_top_left: origin,
            forwards,
            up,
            cache,
            width: self.width,
            height: self.height,
            depth: self.depth,
        }
    }

    /// Finds the pattern in any orientation with its front top left corner within
    /// the pattern's largest dimension of `origin` along each positive axis.
    #[must_use]
    pub fn find<'a>(
        &self,
        level: &'a dyn LevelReader,
        origin: BlockPos,
    ) -> Option<BlockPatternMatch<'a>> {
        let cache = BlockCache::new(level, false);
        let dist = self.width.max(self.height).max(self.depth);
        for test_pos in
            BlockPos::between_closed(origin, origin.offset(dist - 1, dist - 1, dist - 1))
        {
            for forwards in Direction::ALL {
                for up in Direction::ALL {
                    if up == forwards || up == forwards.opposite() {
                        continue;
                    }
                    if self.matches_cached(test_pos, forwards, up, &cache) {
                        return Some(self.create_match(test_pos, forwards, up, cache));
                    }
                }
            }
        }
        None
    }

    /// The position `right` columns, `down` rows and `forwards` aisles from `origin`
    /// in the given orientation; "right" is `forwards_direction` × `up_direction`.
    ///
    /// # Panics
    /// When `forwards_direction` and `up_direction` are parallel, as vanilla throws.
    #[must_use]
    pub fn translate_and_rotate(
        origin: BlockPos,
        forwards_direction: Direction,
        up_direction: Direction,
        right: i32,
        down: i32,
        forwards: i32,
    ) -> BlockPos {
        assert!(
            forwards_direction != up_direction && forwards_direction != up_direction.opposite(),
            "Invalid forwards & up combination"
        );
        let forwards_vector = forwards_direction.offset_vec();
        let up_vector = up_direction.offset_vec();
        let right_vector: IVec3 = forwards_vector.cross(up_vector);
        let offset = up_vector * -down + right_vector * right + forwards_vector * forwards;
        origin.offset(offset.x, offset.y, offset.z)
    }
}

/// Where and how a [`BlockPattern`] was found (vanilla `BlockPattern.BlockPatternMatch`).
///
/// It keeps the cache the pattern was matched with, so blocks read during matching
/// keep the states they had then.
pub struct BlockPatternMatch<'a> {
    front_top_left: BlockPos,
    forwards: Direction,
    up: Direction,
    cache: BlockCache<'a>,
    width: i32,
    height: i32,
    depth: i32,
}

impl BlockPatternMatch<'_> {
    /// Where the pattern's first cell lies.
    #[must_use]
    pub const fn get_front_top_left(&self) -> BlockPos {
        self.front_top_left
    }

    /// The direction aisles go.
    #[must_use]
    pub const fn get_forwards(&self) -> Direction {
        self.forwards
    }

    /// The direction rows go against.
    #[must_use]
    pub const fn get_up(&self) -> Direction {
        self.up
    }

    /// The pattern's columns.
    #[must_use]
    pub const fn get_width(&self) -> i32 {
        self.width
    }

    /// The pattern's rows.
    #[must_use]
    pub const fn get_height(&self) -> i32 {
        self.height
    }

    /// The pattern's aisles.
    #[must_use]
    pub const fn get_depth(&self) -> i32 {
        self.depth
    }

    /// The block `right` columns, `down` rows and `forwards` aisles into the match.
    #[must_use]
    pub fn get_block(&self, right: i32, down: i32, forwards: i32) -> BlockInWorld<'_> {
        self.cache.get(BlockPattern::translate_and_rotate(
            self.front_top_left,
            self.forwards,
            self.up,
            right,
            down,
            forwards,
        ))
    }
}
