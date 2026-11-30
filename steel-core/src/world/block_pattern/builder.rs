//! Vanilla `BlockPatternBuilder`.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::{BlockInWorld, BlockInWorldPredicate, BlockPattern};

/// The character every builder matches against any block.
const ANY_BLOCK: char = ' ';

/// Builds a [`BlockPattern`] from character rows (vanilla `BlockPatternBuilder`).
///
/// Every aisle is a list of equally wide rows, written top to bottom, and every
/// character used needs a predicate. Malformed patterns are programming errors and
/// panic, as vanilla throws.
pub struct BlockPatternBuilder {
    pattern: Vec<Vec<Vec<char>>>,
    lookup: FxHashMap<char, BlockInWorldPredicate>,
    height: usize,
    width: usize,
}

impl BlockPatternBuilder {
    /// An empty builder in which `' '` matches any block.
    #[must_use]
    pub fn start() -> Self {
        let mut lookup: FxHashMap<char, BlockInWorldPredicate> = FxHashMap::default();
        lookup.insert(ANY_BLOCK, Arc::new(|_: &BlockInWorld<'_>| true));
        Self {
            pattern: Vec::new(),
            lookup,
            height: 0,
            width: 0,
        }
    }

    /// Adds the next aisle, its rows written top to bottom.
    ///
    /// # Panics
    /// When the aisle is empty or its size differs from the first aisle's.
    #[must_use]
    pub fn aisle(mut self, rows: &[&str]) -> Self {
        assert!(
            rows.first().is_some_and(|row| !row.is_empty()),
            "Empty pattern for aisle"
        );
        let rows: Vec<Vec<char>> = rows.iter().map(|row| row.chars().collect()).collect();
        if self.pattern.is_empty() {
            self.height = rows.len();
            self.width = rows[0].len();
        }
        assert!(
            rows.len() == self.height,
            "Expected aisle with height of {}, but was given one with a height of {}",
            self.height,
            rows.len()
        );
        for row in &rows {
            assert!(
                row.len() == self.width,
                "Not all rows in the given aisle are the correct width (expected {}, found one with {})",
                self.width,
                row.len()
            );
        }
        self.pattern.push(rows);
        self
    }

    /// Makes `character` match blocks passing `predicate`.
    #[must_use]
    pub fn where_(
        mut self,
        character: char,
        predicate: impl Fn(&BlockInWorld<'_>) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.lookup.insert(character, Arc::new(predicate));
        self
    }

    /// The finished pattern.
    ///
    /// # Panics
    /// When a character in an aisle has no predicate.
    #[must_use]
    pub fn build(self) -> BlockPattern {
        let mut missing: Vec<char> = self
            .pattern
            .iter()
            .flatten()
            .flatten()
            .copied()
            .filter(|character| !self.lookup.contains_key(character))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        assert!(
            missing.is_empty(),
            "Predicates for character(s) {missing:?} are missing"
        );

        let pattern = self
            .pattern
            .iter()
            .map(|aisle| {
                aisle
                    .iter()
                    .map(|row| {
                        row.iter()
                            .filter_map(|character| self.lookup.get(character).cloned())
                            .collect()
                    })
                    .collect()
            })
            .collect();
        BlockPattern::new(pattern)
    }
}
