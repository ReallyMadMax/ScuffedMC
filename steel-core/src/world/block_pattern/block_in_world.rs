//! Vanilla `BlockInWorld` and the per-match block cache vanilla keeps in a
//! `LoadingCache<BlockPos, BlockInWorld>`.

use std::cell::RefCell;

use rustc_hash::FxHashMap;
use steel_utils::{BlockPos, BlockStateId};

use crate::world::LevelReader;

/// Block states read so far by one pattern search, by position.
///
/// A state is read the first time it is asked for and then kept, so later reads see
/// the block as it was when the pattern first looked at it.
pub struct BlockCache<'a> {
    level: &'a dyn LevelReader,
    load_chunks: bool,
    states: RefCell<FxHashMap<BlockPos, BlockStateId>>,
}

impl<'a> BlockCache<'a> {
    /// A cache over `level`; without `load_chunks`, blocks in unloaded chunks have no
    /// state.
    #[must_use]
    pub fn new(level: &'a dyn LevelReader, load_chunks: bool) -> Self {
        Self {
            level,
            load_chunks,
            states: RefCell::new(FxHashMap::default()),
        }
    }

    /// The cached view of the block at `pos`.
    #[must_use]
    pub const fn get(&self, pos: BlockPos) -> BlockInWorld<'_> {
        BlockInWorld { cache: self, pos }
    }

    fn state(&self, pos: BlockPos) -> Option<BlockStateId> {
        if let Some(state) = self.states.borrow().get(&pos) {
            return Some(*state);
        }
        if !self.load_chunks && !self.level.has_chunk_at(pos) {
            return None;
        }
        let state = self.level.get_block_state(pos);
        self.states.borrow_mut().insert(pos, state);
        Some(state)
    }
}

/// One block of a pattern search (vanilla `BlockInWorld`).
///
/// Vanilla also caches the block entity; no ported pattern reads it.
#[derive(Clone, Copy)]
pub struct BlockInWorld<'c> {
    cache: &'c BlockCache<'c>,
    pos: BlockPos,
}

impl<'c> BlockInWorld<'c> {
    /// The block state, or `None` while its chunk is not loaded.
    #[must_use]
    pub fn state(&self) -> Option<BlockStateId> {
        self.cache.state(self.pos)
    }

    /// The level the block is read from.
    #[must_use]
    pub const fn level(&self) -> &'c dyn LevelReader {
        self.cache.level
    }

    /// The block's position.
    #[must_use]
    pub const fn pos(&self) -> BlockPos {
        self.pos
    }

    /// A cell predicate testing the block's state; blocks without a state fail it.
    pub fn has_state(
        predicate: impl Fn(BlockStateId) -> bool + Send + Sync + 'static,
    ) -> impl Fn(&BlockInWorld<'_>) -> bool + Send + Sync + 'static {
        move |block| block.state().is_some_and(&predicate)
    }
}
