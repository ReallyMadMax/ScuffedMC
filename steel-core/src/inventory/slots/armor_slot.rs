use std::sync::{Arc, Weak};

use crate::{
    entity::{SharedEntity, WeakEntity},
    inventory::{
        lock::{ContainerLockGuard, ContainerRef},
        slots::{NormalSlot, Slot, SlotStorage},
    },
    player::Player,
};
use steel_registry::{
    enchantment_effect::EnchantmentEffectComponent, equipment::EquipmentSlot, item_stack::ItemStack,
};
use steel_utils::{DowncastType, DowncastTypeKey};

/// A [`NormalSlot`] that only accepts items equippable in its equipment slot,
/// caps at one item, and respects the prevent-armor-change enchantment effect.
pub struct ArmorSlot {
    base: NormalSlot,
    slot: EquipmentSlot,
    /// The entity wearing the equipment when it is not the menu's player, like the
    /// mount of vanilla `HorseInventoryMenu`'s armor slots.
    owner: Option<WeakEntity>,
}

// SAFETY: This key uniquely identifies Steel's `ArmorSlot`.
unsafe impl DowncastType for ArmorSlot {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:slot/armor");
}

impl ArmorSlot {
    /// Creates a new armor slot.
    pub fn new(container: impl Into<ContainerRef>, index: usize, slot: EquipmentSlot) -> Self {
        Self {
            base: NormalSlot::new(container, index),
            slot,
            owner: None,
        }
    }

    /// Creates an armor slot for `owner`'s equipment, which must accept what goes in
    /// (vanilla `owner.isEquippableInSlot`) and hears of what changes.
    pub fn for_owner(
        container: impl Into<ContainerRef>,
        index: usize,
        slot: EquipmentSlot,
        owner: &SharedEntity,
    ) -> Self {
        Self {
            base: NormalSlot::new(container, index),
            slot,
            owner: Some(Arc::downgrade(owner)),
        }
    }

    /// The entity wearing this slot's equipment when it is not the menu's player.
    #[must_use]
    pub fn owner(&self) -> Option<SharedEntity> {
        self.owner.as_ref().and_then(Weak::upgrade)
    }

    /// Returns the equipment slot this armor slot accepts.
    #[must_use]
    pub const fn equipment_slot(&self) -> EquipmentSlot {
        self.slot
    }

    /// Returns a reference to the container.
    #[must_use]
    pub fn container_ref(&self) -> ContainerRef {
        self.base.container_ref()
    }
}

impl Slot for ArmorSlot {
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
        let Some(owner) = &self.owner else {
            return stack.is_equippable_in_slot(self.slot);
        };
        owner
            .upgrade()
            .as_ref()
            .and_then(|owner| owner.as_living_entity())
            .is_some_and(|owner| owner.is_equippable_in_slot(stack, self.slot))
    }

    fn may_pickup(&self, guard: &ContainerLockGuard, player: &Player) -> bool {
        let item = self.get_item(guard);
        item.is_empty()
            || player.has_infinite_materials()
            || !item.has_enchantment_effect(EnchantmentEffectComponent::PreventArmorChange)
    }

    fn get_max_stack_size(&self, _guard: &ContainerLockGuard) -> i32 {
        1
    }

    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        self.base.set_changed(guard);
    }

    fn get_container_slot(&self) -> usize {
        self.base.get_container_slot()
    }
}
