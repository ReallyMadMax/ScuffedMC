//! Vanilla `ServerLevel`'s village queries, answered from the world's POI storage.

use steel_utils::{BlockPos, SectionPos};

use super::World;
use crate::poi::MAX_VILLAGE_DISTANCE;

/// Vanilla `isVillage`: a position counts as village within this many sections of one.
const VILLAGE_SECTION_DISTANCE: i32 = 1;

impl World {
    /// Whether `pos` lies in a village: at most one section from one.
    #[must_use]
    pub fn is_village(&self, pos: BlockPos) -> bool {
        self.is_close_to_village(pos, VILLAGE_SECTION_DISTANCE)
    }

    /// Vanilla `ServerLevel.isCloseToVillage`: whether a village is at most
    /// `section_distance` sections away.
    #[must_use]
    pub fn is_close_to_village(&self, pos: BlockPos, section_distance: i32) -> bool {
        section_distance <= MAX_VILLAGE_DISTANCE
            && self.sections_to_village(SectionPos::from_block_pos(pos)) <= section_distance
    }

    /// How many sections away the nearest village is, see
    /// [`PointOfInterestStorage::sections_to_village`](crate::poi::PointOfInterestStorage::sections_to_village).
    #[must_use]
    pub fn sections_to_village(&self, section_pos: SectionPos) -> i32 {
        self.poi_storage.lock().sections_to_village(section_pos)
    }
}
