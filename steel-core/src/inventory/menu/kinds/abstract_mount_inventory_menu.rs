//! Vanilla `AbstractMountInventoryMenu`: a mount's saddle and body armor slots, its
//! chest inventory, then the player's inventory. It has no menu type; the client opens
//! it from `ClientboundMountScreenOpenPacket`.

use std::ops::Range;
use std::sync::Arc;

use smallvec::SmallVec;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::{Entity, SharedEntity, WeakEntity};
use crate::inventory::prelude::*;

/// Vanilla `SLOT_SADDLE`.
pub const SLOT_SADDLE: usize = 0;
/// Vanilla `SLOT_BODY_ARMOR`.
pub const SLOT_BODY_ARMOR: usize = 1;
/// Vanilla `SLOT_INVENTORY_START`.
pub const SLOT_INVENTORY_START: usize = 2;
/// Vanilla `stillValid`: the extra reach a mount stays usable from, in blocks.
const MOUNT_INTERACTION_BUFFER: f64 = 4.0;
/// The player's main inventory rows below the mount slots.
const PLAYER_MAIN_SLOTS: usize = 27;
/// The player's hotbar below the main inventory.
const PLAYER_HOTBAR_SLOTS: usize = 9;

/// Vanilla `hasInventoryChanged`: whether `container` is no longer the mount's chest.
pub type HasInventoryChanged = fn(mount: &dyn Entity, container: &ContainerRef) -> bool;

/// Per-menu mount state: the mount and the chest container it was opened with.
pub struct AbstractMountInventoryKind {
    mount: WeakEntity,
    mount_container: ContainerRef,
    mount_container_size: usize,
    has_inventory_changed: HasInventoryChanged,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind.
unsafe impl DowncastType for AbstractMountInventoryKind {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:menu/mount_inventory");
}

impl AbstractMountInventoryKind {
    /// Creates the kind for `mount` and its chest `mount_container`.
    #[must_use]
    pub fn new(
        mount: &SharedEntity,
        mount_container: ContainerRef,
        mount_container_size: usize,
        has_inventory_changed: HasInventoryChanged,
    ) -> Self {
        Self {
            mount: Arc::downgrade(mount),
            mount_container,
            mount_container_size,
            has_inventory_changed,
        }
    }

    /// The mount this menu edits, while it exists.
    #[must_use]
    pub fn mount(&self) -> Option<SharedEntity> {
        self.mount.upgrade()
    }

    fn move_to(
        behavior: &MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        stack: &mut ItemStack,
        range: Range<usize>,
        direction: FillDirection,
    ) -> bool {
        behavior.move_item_stack_to(guard, slot_index, stack, range.start, range.end, direction)
    }

    fn slot_accepts(
        behavior: &MenuBehavior,
        guard: &ContainerLockGuard,
        slot_index: usize,
        stack: &ItemStack,
    ) -> bool {
        behavior
            .slots()
            .get(slot_index)
            .is_some_and(|slot| slot.may_place(stack) && !slot.has_item(guard))
    }
}

impl MenuKind for AbstractMountInventoryKind {
    /// Vanilla `stillValid`: the chest was not replaced, and the mount lives within
    /// reach.
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        let Some(mount) = self.mount() else {
            return false;
        };
        !(self.has_inventory_changed)(mount.as_ref(), &self.mount_container)
            && self.mount_container.still_valid(player)
            && mount.is_alive()
            && player
                .is_within_entity_interaction_range(mount.bounding_box(), MOUNT_INTERACTION_BUFFER)
    }

    /// Vanilla `AbstractMountInventoryMenu.quickMoveStack`.
    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        _player: &Player,
    ) -> Option<ItemStack> {
        let Some(slot) = behavior.slots().get(slot_index) else {
            return Some(ItemStack::empty());
        };
        let clicked = slot.get_item(guard).clone();
        if clicked.is_empty() {
            return Some(ItemStack::empty());
        }
        let mut remaining = clicked.clone();
        let slot_count = behavior.slots().len();
        let player_start = SLOT_INVENTORY_START + self.mount_container_size;

        if slot_index < player_start {
            if !Self::move_to(
                behavior,
                guard,
                slot_index,
                &mut remaining,
                player_start..slot_count,
                FillDirection::Backward,
            ) {
                return Some(ItemStack::empty());
            }
        } else if Self::slot_accepts(behavior, guard, SLOT_BODY_ARMOR, &remaining) {
            if !Self::move_to(
                behavior,
                guard,
                slot_index,
                &mut remaining,
                SLOT_BODY_ARMOR..SLOT_INVENTORY_START,
                FillDirection::Forward,
            ) {
                return Some(ItemStack::empty());
            }
        } else if Self::slot_accepts(behavior, guard, SLOT_SADDLE, &remaining) {
            if !Self::move_to(
                behavior,
                guard,
                slot_index,
                &mut remaining,
                SLOT_SADDLE..SLOT_BODY_ARMOR,
                FillDirection::Forward,
            ) {
                return Some(ItemStack::empty());
            }
        } else if self.mount_container_size == 0
            || !Self::move_to(
                behavior,
                guard,
                slot_index,
                &mut remaining,
                SLOT_INVENTORY_START..player_start,
                FillDirection::Forward,
            )
        {
            // Vanilla shuffles between the main inventory and hotbar, then stops the
            // quick-move loop by returning an empty stack.
            let main_end = player_start + PLAYER_MAIN_SLOTS;
            let hotbar = main_end..main_end + PLAYER_HOTBAR_SLOTS;
            if hotbar.contains(&slot_index) {
                Self::move_to(
                    behavior,
                    guard,
                    slot_index,
                    &mut remaining,
                    player_start..main_end,
                    FillDirection::Forward,
                );
            } else if (player_start..main_end).contains(&slot_index) {
                Self::move_to(
                    behavior,
                    guard,
                    slot_index,
                    &mut remaining,
                    hotbar,
                    FillDirection::Forward,
                );
            }
            behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
            return Some(ItemStack::empty());
        }

        behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
        Some(clicked)
    }

    fn opened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        SmallVec::new()
    }
}
