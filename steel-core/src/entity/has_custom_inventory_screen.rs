//! Vanilla `HasCustomInventoryScreen`: vehicles the inventory key opens.

use crate::entity::Entity;
use crate::player::Player;

/// A vehicle whose own screen the inventory key opens for its rider.
pub trait HasCustomInventoryScreen: Entity {
    /// Vanilla `openCustomInventoryScreen`.
    fn open_custom_inventory_screen(&self, player: &Player);
}
