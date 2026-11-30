use glam::DVec3;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use super::value::MemoryValue;
use crate::entity::SharedEntity;
use crate::entity::ai::brain::behavior::{BlockPosTracker, EntityTracker, PositionTracker};

/// Where a brain wants to walk, how fast, and how close is close enough
/// (vanilla `WalkTarget`).
#[derive(Clone)]
pub struct WalkTarget {
    target: PositionTracker,
    speed_modifier: f32,
    close_enough_dist: i32,
}

impl WalkTarget {
    /// Walks to `target`.
    #[must_use]
    pub const fn new(target: PositionTracker, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self {
            target,
            speed_modifier,
            close_enough_dist,
        }
    }

    /// Walks to the center of `pos`.
    #[must_use]
    pub fn to_block(pos: BlockPos, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self::new(
            BlockPosTracker::new(pos).into(),
            speed_modifier,
            close_enough_dist,
        )
    }

    /// Walks to the center of the block containing `position`.
    #[must_use]
    pub fn to_position(position: DVec3, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self::to_block(
            BlockPos::containing(position.x, position.y, position.z),
            speed_modifier,
            close_enough_dist,
        )
    }

    /// Follows `entity` at its feet.
    #[must_use]
    pub fn to_entity(entity: SharedEntity, speed_modifier: f32, close_enough_dist: i32) -> Self {
        Self::new(
            EntityTracker::new(entity, false).into(),
            speed_modifier,
            close_enough_dist,
        )
    }

    /// What is walked towards.
    #[must_use]
    pub const fn target(&self) -> &PositionTracker {
        &self.target
    }

    /// The navigation speed modifier.
    #[must_use]
    pub const fn speed_modifier(&self) -> f32 {
        self.speed_modifier
    }

    /// The Manhattan distance, in blocks, at which the target counts as reached.
    #[must_use]
    pub const fn close_enough_dist(&self) -> i32 {
        self.close_enough_dist
    }
}

// SAFETY: The owner-scoped type key uniquely identifies WalkTarget.
unsafe impl DowncastType for WalkTarget {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/walk_target");
}

impl MemoryValue for WalkTarget {}
