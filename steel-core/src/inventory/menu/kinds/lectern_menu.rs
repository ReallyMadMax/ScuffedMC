//! Lectern menu.
use steel_registry::{item_stack::ItemStack, vanilla_menu_types};
use steel_utils::Downcast as _;

use crate::{
    block_entity::{SharedBlockEntity, entities::LecternBlockEntity},
    inventory::prelude::*,
    player::player_inventory::Prediction,
};

/// Vanilla `LecternMenu.BUTTON_PREV_PAGE`.
const BUTTON_PREV_PAGE: i32 = 1;
/// Vanilla `LecternMenu.BUTTON_NEXT_PAGE`.
const BUTTON_NEXT_PAGE: i32 = 2;
/// Vanilla `LecternMenu.BUTTON_TAKE_BOOK`.
const BUTTON_TAKE_BOOK: i32 = 3;
/// Vanilla `LecternMenu.BUTTON_PAGE_JUMP_RANGE_START`: buttons at and above jump to a page.
const BUTTON_PAGE_JUMP_RANGE_START: i32 = 100;

/// Builds the lectern menu over a lectern block entity and its book container.
///
/// Vanilla's menu has only the hidden book slot and the page data slot; it adds no player
/// inventory slots.
#[must_use]
pub fn lectern(container_id: u8, block_entity: SharedBlockEntity, book: ContainerRef) -> Menu {
    let mut builder = MenuBuilder::new(&vanilla_menu_types::LECTERN, container_id);
    builder.section_all(book.clone());
    let page = builder.data_slot(0);
    builder.build(LecternKind {
        block_entity,
        book,
        page,
    })
}

/// Per-menu lectern state: the viewed lectern and its page data slot.
pub struct LecternKind {
    block_entity: SharedBlockEntity,
    book: ContainerRef,
    /// Client-facing `DATA_PAGE`, mirrored from the block entity every tick.
    page: DataSlot,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for LecternKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/lectern");
}

impl LecternKind {
    fn lectern(&self) -> Option<&LecternBlockEntity> {
        self.block_entity.downcast_ref::<LecternBlockEntity>()
    }

    /// Vanilla `ContainerData` sync: the client receives the page as a short.
    fn sync_page(&self, behavior: &mut MenuBehavior, page: i32) {
        let [low, high, _, _] = page.to_le_bytes();
        self.page.set(behavior, i16::from_le_bytes([low, high]));
    }

    /// Syncs the page from a guard that already holds the book container.
    fn sync_locked_page(&self, behavior: &mut MenuBehavior, guard: &ContainerLockGuard) {
        if let Some(page) = LecternBlockEntity::locked_page(guard, &self.book) {
            self.sync_page(behavior, page);
        }
    }

    /// Vanilla `setData(DATA_PAGE, page)`.
    fn set_page(&self, behavior: &mut MenuBehavior, page: i32) {
        if let Some(lectern) = self.lectern() {
            lectern.set_page(page);
            self.sync_page(behavior, lectern.page());
        }
    }
}

impl MenuKind for LecternKind {
    /// Vanilla `bookAccess.stillValid`: the lectern is in range and still holds a book.
    ///
    /// Menu validity checks run without container guards, so reading the book is safe here.
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        self.book.still_valid(player) && self.lectern().is_some_and(LecternBlockEntity::has_book)
    }

    fn on_open(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
        self.sync_locked_page(behavior, guard);
    }

    fn on_tick(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
        self.sync_locked_page(behavior, guard);
    }

    /// Vanilla `LecternMenu.clickMenuButton`.
    fn click_menu_button(
        &mut self,
        behavior: &mut MenuBehavior,
        button_id: i32,
        player: &Player,
    ) -> bool {
        if button_id >= BUTTON_PAGE_JUMP_RANGE_START {
            self.set_page(behavior, button_id - BUTTON_PAGE_JUMP_RANGE_START);
            return true;
        }
        let current_page = self.lectern().map_or(0, LecternBlockEntity::page);
        match button_id {
            BUTTON_PREV_PAGE => {
                self.set_page(behavior, current_page - 1);
                true
            }
            BUTTON_NEXT_PAGE => {
                self.set_page(behavior, current_page + 1);
                true
            }
            BUTTON_TAKE_BOOK => {
                if !player.abilities.lock().may_build {
                    return false;
                }
                let book = self
                    .lectern()
                    .map_or_else(ItemStack::empty, LecternBlockEntity::take_book);
                player.add_item_or_drop(book, Prediction::Predicted);
                true
            }
            _ => false,
        }
    }

    /// Vanilla `quickMoveStack` always returns empty.
    fn quick_move(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _slot_index: usize,
        _player: &Player,
    ) -> Option<ItemStack> {
        Some(ItemStack::empty())
    }
}
