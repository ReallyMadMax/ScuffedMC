use steel_utils::{DowncastType, DowncastTypeKey, GlobalPos};

use super::value::MemoryValue;

/// A set of dimension-qualified block positions, the value of vanilla
/// `MemoryModuleType<Set<GlobalPos>>`.
///
/// Vanilla keeps a `HashSet`; Steel keeps insertion order, which only changes the
/// order positions are saved in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalPosSet(Vec<GlobalPos>);

impl GlobalPosSet {
    /// An empty set.
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Whether `pos` is in the set.
    #[must_use]
    pub fn contains(&self, pos: &GlobalPos) -> bool {
        self.0.contains(pos)
    }

    /// Adds `pos`, returning whether it was new.
    pub fn insert(&mut self, pos: GlobalPos) -> bool {
        if self.contains(&pos) {
            return false;
        }
        self.0.push(pos);
        true
    }

    /// Removes `pos`, returning whether it was present.
    pub fn remove(&mut self, pos: &GlobalPos) -> bool {
        let len = self.0.len();
        self.0.retain(|present| present != pos);
        self.0.len() != len
    }

    /// How many positions the set holds.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the set holds no positions.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The positions in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &GlobalPos> {
        self.0.iter()
    }

    /// Keeps only the positions `keep` accepts (vanilla's iterator removal).
    pub fn retain(&mut self, keep: impl FnMut(&GlobalPos) -> bool) {
        self.0.retain(keep);
    }
}

impl FromIterator<GlobalPos> for GlobalPosSet {
    fn from_iter<I: IntoIterator<Item = GlobalPos>>(iter: I) -> Self {
        let mut set = Self::new();
        for pos in iter {
            set.insert(pos);
        }
        set
    }
}

// SAFETY: The owner-scoped type key uniquely identifies GlobalPosSet.
unsafe impl DowncastType for GlobalPosSet {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/global_pos_set");
}

impl MemoryValue for GlobalPosSet {
    fn is_empty_collection(&self) -> bool {
        self.0.is_empty()
    }
}
