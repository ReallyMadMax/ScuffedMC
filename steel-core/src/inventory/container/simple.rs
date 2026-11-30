use std::mem;

use steel_registry::item_stack::ItemStack;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::inventory::container::Container;

/// A Simple Container
pub struct SimpleContainer {
    items: Vec<ItemStack>,
    /// `set_changed` calls so far, which the menus vanilla builds a
    /// `SimpleContainer` for receive as `slotsChanged`.
    times_changed: u32,
}

// SAFETY: This key is owned by Steel and uniquely identifies `SimpleContainer`.
unsafe impl DowncastType for SimpleContainer {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/simple");
}

impl SimpleContainer {
    /// Creates a new Simple Container
    #[must_use]
    pub fn new(size: usize) -> Self {
        Self {
            items: vec![ItemStack::empty(); size],
            times_changed: 0,
        }
    }

    /// Creates a Simple Container with already initialized items
    #[must_use]
    pub const fn from_items(items: Vec<ItemStack>) -> Self {
        Self {
            items,
            times_changed: 0,
        }
    }

    /// Empties the container, returning the stacks it held.
    pub fn remove_all_items(&mut self) -> Vec<ItemStack> {
        let removed = self
            .items
            .iter_mut()
            .filter(|item| !item.is_empty())
            .map(mem::take)
            .collect();
        self.set_changed();
        removed
    }

    /// Adds as much of `item_stack` as fits, first onto matching stacks and then into the
    /// first empty slot, returning what is left over.
    #[must_use]
    pub fn add_item(&mut self, item_stack: &ItemStack) -> ItemStack {
        if item_stack.is_empty() {
            return ItemStack::empty();
        }

        let mut remaining = item_stack.clone();
        self.move_item_to_occupied_slots_with_same_type(&mut remaining);
        if remaining.is_empty() {
            return ItemStack::empty();
        }
        self.move_item_to_empty_slots(&mut remaining);
        remaining
    }

    /// Whether some slot is empty or holds a matching stack with room left.
    #[must_use]
    pub fn can_add_item(&self, item_stack: &ItemStack) -> bool {
        self.items.iter().any(|target| {
            target.is_empty()
                || ItemStack::is_same_item_same_components(target, item_stack)
                    && target.count() < target.max_stack_size()
        })
    }

    /// Replaces the contents with `items`, added one after another (vanilla
    /// `fromItemList`).
    pub fn replace_with_item_list(&mut self, items: impl IntoIterator<Item = ItemStack>) {
        self.clear_content();
        for item in items {
            let _ = self.add_item(&item);
        }
    }

    /// The non-empty stacks, in slot order (vanilla `storeAsItemList`).
    #[must_use]
    pub fn store_as_item_list(&self) -> Vec<ItemStack> {
        self.items
            .iter()
            .filter(|item| !item.is_empty())
            .cloned()
            .collect()
    }

    /// Puts the whole of `source` into the first empty slot.
    fn move_item_to_empty_slots(&mut self, source: &mut ItemStack) {
        if let Some(slot) = self.items.iter().position(ItemStack::is_empty) {
            self.set_item(slot, mem::take(source));
        }
    }

    fn move_item_to_occupied_slots_with_same_type(&mut self, source: &mut ItemStack) {
        for slot in 0..self.items.len() {
            if !ItemStack::is_same_item_same_components(&self.items[slot], source) {
                continue;
            }
            let max_count = self.get_max_stack_size_for_item(&self.items[slot]);
            let diff = source.count().min(max_count - self.items[slot].count());
            if diff > 0 {
                self.items[slot].grow(diff);
                source.shrink(diff);
                self.set_changed();
            }
            if source.is_empty() {
                return;
            }
        }
    }
}

impl Container for SimpleContainer {
    fn items(&self) -> &[ItemStack] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [ItemStack] {
        &mut self.items
    }

    fn set_item(&mut self, slot: usize, stack: ItemStack) {
        self.items[slot] = stack;
        self.set_changed();
    }

    fn remove_item(&mut self, slot: usize, count: i32) -> ItemStack {
        let item = &mut self.items[slot];
        if item.is_empty() || count <= 0 {
            return ItemStack::empty();
        }
        let removed = item.split(count);
        self.set_changed();
        removed
    }

    fn set_changed(&mut self) {
        self.times_changed = self.times_changed.wrapping_add(1);
    }

    fn menu_change_count(&self) -> u32 {
        self.times_changed
    }
}
