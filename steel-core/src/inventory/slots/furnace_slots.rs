//! Furnace-specific input, fuel, and result slots.

use std::sync::atomic::{AtomicI32, Ordering};

use steel_registry::REGISTRY;
use steel_registry::item_stack::ItemStack;
use steel_registry::recipe::UntypedRecipeRef;
use steel_registry::vanilla_items;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::behavior::ITEM_BEHAVIORS;
use crate::block_entity::entities::{FurnaceContainer, pop_furnace_experience};
use crate::entity::Entity as _;
use crate::inventory::container::Container as _;
use crate::inventory::fuel_values::VANILLA_FUEL_VALUES;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef};
use crate::inventory::slots::{NormalSlot, Slot, SlotStorage};
use crate::player::Player;
use crate::player::advancement::triggers;

/// Accepts furnace fuel and empty buckets, with Vanilla's bucket stack limit.
pub struct FurnaceFuelSlot {
    base: NormalSlot,
}

// SAFETY: This Steel-owned key uniquely identifies furnace fuel slots.
unsafe impl DowncastType for FurnaceFuelSlot {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:slot/furnace_fuel");
}

impl FurnaceFuelSlot {
    /// Creates a furnace fuel slot.
    #[must_use]
    pub fn new(container: impl Into<ContainerRef>, index: usize) -> Self {
        Self {
            base: NormalSlot::new(container, index),
        }
    }
}

impl Slot for FurnaceFuelSlot {
    fn storage(&self) -> &SlotStorage {
        self.base.storage()
    }

    fn get_item<'a>(&self, guard: &'a ContainerLockGuard) -> &'a ItemStack {
        self.base.get_item(guard)
    }

    fn get_item_mut<'a>(&self, guard: &'a mut ContainerLockGuard) -> &'a mut ItemStack {
        self.base.get_item_mut(guard)
    }

    fn set_item(&self, guard: &mut ContainerLockGuard, stack: ItemStack) {
        self.base.set_item(guard, stack);
    }

    fn may_place(&self, stack: &ItemStack) -> bool {
        VANILLA_FUEL_VALUES.is_fuel(stack.item()) || stack.is(&vanilla_items::BUCKET)
    }

    fn get_max_stack_size(&self, guard: &ContainerLockGuard) -> i32 {
        self.base.get_max_stack_size(guard)
    }

    fn get_max_stack_size_for_item(&self, guard: &ContainerLockGuard, stack: &ItemStack) -> i32 {
        if stack.is(&vanilla_items::BUCKET) {
            1
        } else {
            self.base.get_max_stack_size_for_item(guard, stack)
        }
    }

    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        self.base.set_changed(guard);
    }

    fn get_container_slot(&self) -> usize {
        self.base.get_container_slot()
    }
}

/// Rejects insertion and awards accumulated cooking XP and crafted stats when
/// output is taken.
///
/// Output taken by a hotbar swap awards no crafted stat, matching vanilla.
pub struct FurnaceResultSlot {
    base: NormalSlot,
    remove_count: AtomicI32,
}

// SAFETY: This Steel-owned key uniquely identifies furnace result slots.
unsafe impl DowncastType for FurnaceResultSlot {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:slot/furnace_result");
}

impl FurnaceResultSlot {
    /// Creates a furnace result slot.
    #[must_use]
    pub fn new(container: impl Into<ContainerRef>, index: usize) -> Self {
        Self {
            base: NormalSlot::new(container, index),
            remove_count: AtomicI32::new(0),
        }
    }

    fn check_take_achievements(&self, stack: &mut ItemStack, player: &Player) {
        let count = self.remove_count.swap(0, Ordering::Relaxed);
        if count > 0 {
            ITEM_BEHAVIORS.on_crafted_by(stack, player, count);
        }
    }
}

impl Slot for FurnaceResultSlot {
    fn storage(&self) -> &SlotStorage {
        self.base.storage()
    }

    fn get_item<'a>(&self, guard: &'a ContainerLockGuard) -> &'a ItemStack {
        self.base.get_item(guard)
    }

    fn get_item_mut<'a>(&self, guard: &'a mut ContainerLockGuard) -> &'a mut ItemStack {
        self.base.get_item_mut(guard)
    }

    fn set_item(&self, guard: &mut ContainerLockGuard, stack: ItemStack) {
        self.base.set_item(guard, stack);
    }

    fn may_place(&self, _stack: &ItemStack) -> bool {
        false
    }

    fn get_max_stack_size(&self, guard: &ContainerLockGuard) -> i32 {
        self.base.get_max_stack_size(guard)
    }

    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        self.base.set_changed(guard);
    }

    fn get_container_slot(&self) -> usize {
        self.base.get_container_slot()
    }

    fn on_quick_craft(&self, stack: &ItemStack, player: &Player) {
        self.remove_count
            .fetch_add(stack.count(), Ordering::Relaxed);
        self.check_take_achievements(&mut stack.clone(), player);
    }

    fn remove(&self, guard: &mut ContainerLockGuard, amount: i32) -> ItemStack {
        let item = self.get_item_mut(guard);
        if item.is_empty() || amount <= 0 {
            return ItemStack::empty();
        }
        let removed = item.split(amount);
        self.remove_count
            .fetch_add(removed.count(), Ordering::Relaxed);
        removed
    }

    fn on_take(
        &self,
        guard: &mut ContainerLockGuard,
        stack: &mut ItemStack,
        player: &Player,
    ) -> Option<ItemStack> {
        self.check_take_achievements(stack, player);
        let (container, _) = self.storage().physical_backing()?;
        let container_id = container.container_id();
        let taken = guard
            .get_typed_mut::<FurnaceContainer>(container_id)
            .map(|furnace| {
                let items: Vec<ItemStack> = (0..furnace.get_container_size())
                    .map(|slot| furnace.get_item(slot).clone())
                    .collect();
                (furnace.take_recipes_used(), items)
            });
        self.base.set_changed(guard);
        if let Some((recipes, items)) = taken {
            // Vanilla `awardUsedRecipesAndPopExperience`: experience, then the recipes, then
            // `recipe_crafted` for each with the furnace's items. All fire triggers, so they
            // run unlocked.
            guard.run_unlocked(|| {
                let used: Vec<UntypedRecipeRef> = recipes
                    .keys()
                    .filter_map(|key| REGISTRY.recipes.by_key(key))
                    .collect();
                pop_furnace_experience(&player.get_world(), player.position(), recipes);
                player.award_recipes(&used);
                for recipe in used {
                    triggers::recipe_crafted(player, recipe, &items);
                }
            });
        }
        None
    }
}
