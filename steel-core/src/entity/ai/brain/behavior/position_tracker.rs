use glam::DVec3;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::entity::ai::brain::memory::{self, MemoryValue};
use crate::entity::{Entity, LivingEntity, SharedEntity};

/// A position a brain looks or walks towards (vanilla `PositionTracker`).
///
/// Vanilla's interface has exactly two implementations, so Steel uses a closed enum.
#[derive(Clone)]
pub enum PositionTracker {
    Entity(EntityTracker),
    Block(BlockPosTracker),
}

impl PositionTracker {
    /// The precise position to look at.
    #[must_use]
    pub fn current_position(&self) -> DVec3 {
        match self {
            Self::Entity(tracker) => tracker.current_position(),
            Self::Block(tracker) => tracker.current_position(),
        }
    }

    /// The block to path towards.
    #[must_use]
    pub fn current_block_position(&self) -> BlockPos {
        match self {
            Self::Entity(tracker) => tracker.current_block_position(),
            Self::Block(tracker) => tracker.current_block_position(),
        }
    }

    /// Whether `body` can still see what is tracked.
    #[must_use]
    pub fn is_visible_by(&self, body: &dyn LivingEntity) -> bool {
        match self {
            Self::Entity(tracker) => tracker.is_visible_by(body),
            Self::Block(_) => true,
        }
    }
}

impl From<EntityTracker> for PositionTracker {
    fn from(tracker: EntityTracker) -> Self {
        Self::Entity(tracker)
    }
}

impl From<BlockPosTracker> for PositionTracker {
    fn from(tracker: BlockPosTracker) -> Self {
        Self::Block(tracker)
    }
}

// SAFETY: The owner-scoped type key uniquely identifies PositionTracker.
unsafe impl DowncastType for PositionTracker {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/position_tracker");
}

impl MemoryValue for PositionTracker {}

/// Tracks a moving entity (vanilla `EntityTracker`).
#[derive(Clone)]
pub struct EntityTracker {
    entity: SharedEntity,
    track_eye_height: bool,
    target_eye_height: bool,
}

impl EntityTracker {
    /// Tracks `entity`, looking at its eyes when `track_eye_height` is set.
    #[must_use]
    pub const fn new(entity: SharedEntity, track_eye_height: bool) -> Self {
        Self::with_target_eye_height(entity, track_eye_height, false)
    }

    /// Tracks `entity`, also pathing to the block at its eyes when `target_eye_height` is set.
    #[must_use]
    pub const fn with_target_eye_height(
        entity: SharedEntity,
        track_eye_height: bool,
        target_eye_height: bool,
    ) -> Self {
        Self {
            entity,
            track_eye_height,
            target_eye_height,
        }
    }

    /// The tracked entity.
    #[must_use]
    pub const fn entity(&self) -> &SharedEntity {
        &self.entity
    }

    fn current_position(&self) -> DVec3 {
        let position = self.entity.position();
        if self.track_eye_height {
            position + DVec3::new(0.0, self.entity.get_eye_height(), 0.0)
        } else {
            position
        }
    }

    fn current_block_position(&self) -> BlockPos {
        if self.target_eye_height {
            let position = self.entity.position();
            BlockPos::containing(position.x, self.entity.get_eye_y(), position.z)
        } else {
            self.entity.block_position()
        }
    }

    fn is_visible_by(&self, body: &dyn LivingEntity) -> bool {
        let Some(living) = self.entity.as_living_entity() else {
            return true;
        };
        if !Entity::is_alive(living) {
            return false;
        }

        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .is_some_and(|visible| visible.contains(body, living))
    }
}

/// Tracks a fixed block (vanilla `BlockPosTracker`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockPosTracker {
    block_pos: BlockPos,
    center_position: DVec3,
}

impl BlockPosTracker {
    /// Tracks the center of `block_pos`.
    #[must_use]
    pub fn new(block_pos: BlockPos) -> Self {
        Self {
            block_pos,
            center_position: block_pos.get_center(),
        }
    }

    /// Tracks the exact position `position` and the block containing it.
    #[must_use]
    pub const fn at(position: DVec3) -> Self {
        Self {
            block_pos: BlockPos::containing(position.x, position.y, position.z),
            center_position: position,
        }
    }

    const fn current_position(&self) -> DVec3 {
        self.center_position
    }

    const fn current_block_position(&self) -> BlockPos {
        self.block_pos
    }
}
