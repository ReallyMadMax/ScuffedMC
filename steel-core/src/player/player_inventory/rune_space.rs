//! Only the top-left stack exists. Compute reservations from nearby anchors so
//! removals, saves and drops never create phantom items or need a second store.
use super::PlayerInventory;
use crate::heritage::powers::wand::{inventory_slots, is_wand};
use steel_registry::item_stack::ItemStack;

impl PlayerInventory {
    const WIDTH: usize = Self::SELECTION_SIZE as usize;

    pub(super) fn covered(&self, slot: usize, except: usize) -> bool {
        let left = !slot.is_multiple_of(Self::WIDTH);
        let above = slot >= Self::MAIN.start + Self::WIDTH;
        let occupied = |index: usize, minimum| {
            index != except && inventory_slots(&self.items[index]) >= minimum
        };
        (left && occupied(slot - 1, 2))
            || (above
                && (occupied(slot - Self::WIDTH, 4)
                    || (left && occupied(slot - Self::WIDTH - 1, 4))))
    }

    pub(super) fn fits(&self, slot: usize, stack: &ItemStack) -> bool {
        if slot == Self::SLOT_OFFHAND && is_wand(stack) {
            return false;
        }
        let size = inventory_slots(stack);
        if slot >= Self::INVENTORY_SIZE {
            return size == 1;
        }
        if self.covered(slot, slot) {
            return false;
        }
        if size == 1 {
            return true;
        }
        let available =
            |index: usize| self.get_items()[index].is_empty() && !self.covered(index, slot);
        if (slot + 1).is_multiple_of(Self::WIDTH) || !available(slot + 1) {
            return false;
        }
        size == 2
            || (Self::MAIN.contains(&slot)
                && Self::MAIN.contains(&(slot + Self::WIDTH))
                && available(slot + Self::WIDTH)
                && available(slot + Self::WIDTH + 1))
    }
}
