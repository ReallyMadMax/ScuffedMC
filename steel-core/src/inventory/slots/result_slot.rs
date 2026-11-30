use std::{
    mem,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
};

use steel_registry::item_stack::ItemStack;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::{
    behavior::ITEM_BEHAVIORS,
    inventory::{
        lock::{ContainerLockGuard, ContainerRef},
        slots::{ResultHandler, Slot, SlotStorage},
    },
    player::Player,
};

/// How a [`ResultSlot`] reports the items taken from it as crafted.
enum CraftedBy {
    /// Taken items are not crafted, like loom or grindstone output.
    Nothing,
    /// Taken items run the item's crafted hook without awarding a stat, like
    /// cartography table output.
    Item,
    /// Vanilla `ResultSlot`: taken items award `ITEM_CRAFTED`, counted like its
    /// `removeCount`, and run the item's crafted hook.
    Crafting(AtomicI32),
}

/// A fake Slot that contains the resulting item of f.e. a craft
pub struct ResultSlot {
    handler: Arc<dyn ResultHandler + Send + Sync>,
    storage: SlotStorage,
    crafted_by: CraftedBy,
}

// SAFETY: This key uniquely identifies Steel's `ResultSlot`.
unsafe impl DowncastType for ResultSlot {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:slot/result");
}

impl ResultSlot {
    /// Creates a result slot whose taken items are not crafted.
    pub fn new(handler: impl ResultHandler + 'static) -> Self {
        Self::with_crafted_by(handler, CraftedBy::Nothing)
    }

    /// Creates a result slot whose taken items run their crafted hook
    /// ([`ItemBehavior::on_crafted_by`](crate::behavior::ItemBehavior::on_crafted_by))
    /// without awarding `ITEM_CRAFTED`.
    pub fn post_processed(handler: impl ResultHandler + 'static) -> Self {
        Self::with_crafted_by(handler, CraftedBy::Item)
    }

    /// Creates a crafting result slot whose taken items award `ITEM_CRAFTED`.
    pub fn crafting(handler: impl ResultHandler + 'static) -> Self {
        Self::with_crafted_by(handler, CraftedBy::Crafting(AtomicI32::new(0)))
    }

    fn with_crafted_by(handler: impl ResultHandler + 'static, crafted_by: CraftedBy) -> Self {
        let result_container = handler.result_container();
        let storage =
            SlotStorage::physical(result_container, 0).with_dependencies(handler.dependencies());
        Self {
            handler: Arc::new(handler),
            storage,
            crafted_by,
        }
    }

    /// Vanilla `ResultSlot.checkTakeAchievements`.
    fn check_take_achievements(&self, stack: &mut ItemStack, player: &Player) {
        let CraftedBy::Crafting(remove_count) = &self.crafted_by else {
            return;
        };
        let count = remove_count.swap(0, Ordering::Relaxed);
        if count > 0 {
            ITEM_BEHAVIORS.on_crafted_by(stack, player, count);
        }
    }

    /// Returns the result container this slot derived from its handler.
    pub(crate) fn result_container(&self) -> &ContainerRef {
        let Some((container, _)) = self.storage.physical_backing() else {
            unreachable!("ResultSlot always has physical storage");
        };
        container
    }
}

impl Slot for ResultSlot {
    fn storage(&self) -> &SlotStorage {
        &self.storage
    }

    fn get_item<'a>(&self, guard: &'a ContainerLockGuard) -> &'a ItemStack {
        guard
            .get(self.result_container().container_id())
            .expect("failed to get item from result container")
            .get_item(0)
    }

    fn get_item_mut<'a>(&self, guard: &'a mut ContainerLockGuard) -> &'a mut ItemStack {
        guard
            .get_mut(self.result_container().container_id())
            .expect("failed to get item mutabily from result container")
            .get_item_mut(0)
    }

    fn set_item(&self, guard: &mut ContainerLockGuard, stack: ItemStack) {
        guard
            .get_mut(self.result_container().container_id())
            .expect("failed to get item mutabily from result container")
            .set_item(0, stack);
    }

    fn get_max_stack_size(&self, guard: &ContainerLockGuard) -> i32 {
        guard
            .get(self.result_container().container_id())
            .expect("result container not locked")
            .get_max_stack_size()
    }

    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        guard
            .get_mut(self.result_container().container_id())
            .expect("result container not locked")
            .set_changed();
    }

    fn get_container_slot(&self) -> usize {
        0
    }

    /// Like vanilla, crafting results are crafted before their inputs are
    /// consumed, other post-processed results after.
    fn on_take(
        &self,
        guard: &mut ContainerLockGuard,
        stack: &mut ItemStack,
        player: &Player,
    ) -> Option<ItemStack> {
        self.check_take_achievements(stack, player);
        let remainder = self.handler.on_result_taken(guard, player);
        if matches!(self.crafted_by, CraftedBy::Item) {
            ITEM_BEHAVIORS
                .get_behavior(stack.item())
                .on_crafted_by(stack, player);
        }
        remainder
    }

    fn remove(&self, guard: &mut ContainerLockGuard, amount: i32) -> ItemStack {
        if let CraftedBy::Crafting(remove_count) = &self.crafted_by {
            let count = self.get_item(guard).count();
            if count > 0 {
                remove_count.fetch_add(amount.min(count), Ordering::Relaxed);
            }
        }
        mem::take(self.get_item_mut(guard))
    }

    /// Like vanilla, this crafts a copy of the result that the menu then discards,
    /// so a shift-click crafts a post-processed result twice.
    fn on_quick_craft(&self, stack: &ItemStack, player: &Player) {
        let CraftedBy::Crafting(remove_count) = &self.crafted_by else {
            return;
        };
        remove_count.fetch_add(stack.count(), Ordering::Relaxed);
        self.check_take_achievements(&mut stack.clone(), player);
    }

    fn on_swap_craft(&self, count: i32) {
        if let CraftedBy::Crafting(remove_count) = &self.crafted_by {
            remove_count.fetch_add(count, Ordering::Relaxed);
        }
    }

    /// Crafted results are cloned post-processed but award no stat.
    fn safe_clone(&self, guard: &ContainerLockGuard, player: &Player) -> ItemStack {
        let item = self.get_item(guard);
        let mut clone = item.copy_with_count(item.max_stack_size());
        if !matches!(self.crafted_by, CraftedBy::Nothing) {
            ITEM_BEHAVIORS
                .get_behavior(clone.item())
                .on_crafted_by(&mut clone, player);
        }
        clone
    }

    fn is_fake(&self) -> bool {
        true
    }

    fn allow_modification(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
        false
    }

    fn may_place(&self, _stack: &ItemStack) -> bool {
        false
    }

    fn may_pickup(&self, guard: &ContainerLockGuard, player: &Player) -> bool {
        self.handler.is_result_valid(guard, player)
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::locks::IntoShared;

    use super::*;
    use crate::inventory::container::SimpleContainer;

    struct NoopResultHandler(ContainerRef);

    impl ResultHandler for NoopResultHandler {
        fn result_container(&self) -> ContainerRef {
            self.0.clone()
        }

        fn dependencies(&self) -> Vec<ContainerRef> {
            Vec::new()
        }

        fn update_result(&self, _guard: &mut ContainerLockGuard, _player: &Player) {}

        fn on_result_taken(
            &self,
            _guard: &mut ContainerLockGuard,
            _player: &Player,
        ) -> Option<ItemStack> {
            None
        }

        fn is_result_valid(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
            true
        }
    }

    #[test]
    fn constructor_uses_the_handlers_result_container() {
        let container = ContainerRef::from(SimpleContainer::new(1).into_shared());
        let expected = container.container_id();

        let slot = ResultSlot::new(NoopResultHandler(container));

        assert_eq!(slot.storage().physical_key(), Some((expected, 0)));
    }
}
