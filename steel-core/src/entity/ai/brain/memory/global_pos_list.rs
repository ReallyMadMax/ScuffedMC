use std::ops::Deref;

use steel_utils::{DowncastType, DowncastTypeKey, GlobalPos};

use super::value::MemoryValue;

/// An ordered list of dimension-qualified block positions, the value of vanilla
/// `MemoryModuleType<List<GlobalPos>>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalPosList(Vec<GlobalPos>);

impl GlobalPosList {
    /// Collects `positions` in order.
    #[must_use]
    pub const fn new(positions: Vec<GlobalPos>) -> Self {
        Self(positions)
    }

    /// The positions in order.
    #[must_use]
    pub fn into_vec(self) -> Vec<GlobalPos> {
        self.0
    }
}

impl Deref for GlobalPosList {
    type Target = [GlobalPos];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

// SAFETY: The owner-scoped type key uniquely identifies GlobalPosList.
unsafe impl DowncastType for GlobalPosList {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/global_pos_list");
}

impl MemoryValue for GlobalPosList {
    fn is_empty_collection(&self) -> bool {
        self.0.is_empty()
    }
}
