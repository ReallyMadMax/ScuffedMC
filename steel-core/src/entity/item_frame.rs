//! Shared item-frame entity behavior.

use steel_registry::item_stack::ItemStack;
use steel_utils::{BlockPos, Direction};

use super::Entity;

/// Vanilla `ItemFrame` behavior used by comparators and maps.
pub trait ItemFrame: Entity {
    /// Returns the direction from the backing block toward the frame.
    fn direction(&self) -> Direction;

    /// Returns the block position the frame hangs in.
    fn pos(&self) -> BlockPos;

    /// Returns a copy of the framed item.
    fn get_item(&self) -> ItemStack;

    /// Returns the comparator signal strength for this frame: 0 when empty,
    /// otherwise derived from the framed item's rotation.
    fn analog_output(&self) -> i32;
}
