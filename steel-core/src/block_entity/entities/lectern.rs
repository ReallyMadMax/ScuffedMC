//! Lectern block entity implementation.

use std::mem;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::data_components::vanilla_components::{
    WRITABLE_BOOK_CONTENT, WRITTEN_BOOK_CONTENT,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_block_entity_types, vanilla_blocks};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

use crate::behavior::blocks::LecternBlock;
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::inventory::container::Container;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef, SharedContainer};
use crate::world::{LevelReader as _, World};

/// Vanilla `LecternBlockEntity.SLOT_BOOK`.
pub const LECTERN_BOOK_SLOT: usize = 0;

const BOOK_NBT_KEY: &str = "Book";
const PAGE_NBT_KEY: &str = "Page";
const MAX_BOOKS: i32 = 1;
/// Comparator output spans 14 steps of page progress plus one for holding a book.
const PAGE_PROGRESS_SIGNAL_STEPS: f32 = 14.0;
/// Dropped books spawn a quarter block toward the lectern's facing, one block up.
const BOOK_DROP_FACING_OFFSET: f32 = 0.25;
const BLOCK_CENTER_OFFSET: f64 = 0.5;
const BOOK_DROP_HEIGHT: f64 = 1.0;

/// Vanilla `Mth.clamp(page, 0, pageCount - 1)`.
///
/// Vanilla clamps as `min(max(page, 0), pageCount - 1)`, so a book without pages
/// yields `-1`; [`i32::clamp`] would panic for that range.
const fn clamp_page(page: i32, page_count: i32) -> i32 {
    let at_least_first = if page < 0 { 0 } else { page };
    let last = page_count - 1;
    if at_least_first > last {
        last
    } else {
        at_least_first
    }
}

fn get_page_count(book: &ItemStack) -> i32 {
    let pages = book.get(WRITTEN_BOOK_CONTENT).map_or_else(
        || {
            book.get(WRITABLE_BOOK_CONTENT)
                .map_or(0, |content| content.pages().len())
        },
        |content| content.pages().len(),
    );
    i32::try_from(pages).unwrap_or(i32::MAX)
}

/// Vanilla `bookAccess`: a one-slot view of the lectern's book.
struct LecternContainer {
    book: [ItemStack; 1],
    page: i32,
    page_count: i32,
    /// `onBookItemRemove` ran under the container lock; its world update is still pending.
    book_removed_pending: bool,
}

// SAFETY: This key is owned by Steel and uniquely identifies the lockable lectern book view.
unsafe impl DowncastType for LecternContainer {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/lectern");
}

impl LecternContainer {
    /// Vanilla `onBookItemRemove`, minus the world update published after unlocking.
    const fn on_book_item_remove(&mut self) {
        self.page = 0;
        self.page_count = 0;
        self.book_removed_pending = true;
    }

    fn has_book(&self) -> bool {
        let book = &self.book[LECTERN_BOOK_SLOT];
        book.has(WRITABLE_BOOK_CONTENT) || book.has(WRITTEN_BOOK_CONTENT)
    }
}

impl Container for LecternContainer {
    fn items(&self) -> &[ItemStack] {
        &self.book
    }

    fn items_mut(&mut self) -> &mut [ItemStack] {
        &mut self.book
    }

    /// Vanilla `bookAccess.setItem` ignores writes; books arrive through `setBook`.
    fn set_item(&mut self, _slot: usize, _stack: ItemStack) {}

    fn remove_item(&mut self, slot: usize, count: i32) -> ItemStack {
        if slot != LECTERN_BOOK_SLOT {
            return ItemStack::empty();
        }
        let result = self.book[LECTERN_BOOK_SLOT].split(count);
        if self.book[LECTERN_BOOK_SLOT].is_empty() {
            self.on_book_item_remove();
        }
        result
    }

    fn remove_item_no_update(&mut self, slot: usize) -> ItemStack {
        if slot != LECTERN_BOOK_SLOT {
            return ItemStack::empty();
        }
        let previous = mem::take(&mut self.book[LECTERN_BOOK_SLOT]);
        self.on_book_item_remove();
        previous
    }

    fn get_max_stack_size(&self) -> i32 {
        MAX_BOOKS
    }

    fn set_changed(&mut self) {}

    fn can_place_item(&self, _slot: usize, _stack: &ItemStack) -> bool {
        false
    }
}

/// Vanilla `LecternBlockEntity`: the displayed book and its open page.
pub struct LecternBlockEntity {
    base: Arc<BlockEntityBase>,
    container: Arc<SyncMutex<LecternContainer>>,
    container_ref: ContainerRef,
}

// SAFETY: This key is owned by Steel and uniquely identifies `LecternBlockEntity`.
unsafe impl DowncastType for LecternBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/lectern");
}

impl LecternBlockEntity {
    /// Creates an empty lectern block entity.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        let callback_level = Weak::clone(&level);
        let base = Arc::new(BlockEntityBase::new(
            &vanilla_block_entity_types::LECTERN,
            level,
            pos,
            state,
        ));
        let container = Arc::new(SyncMutex::new(LecternContainer {
            book: [ItemStack::empty()],
            page: 0,
            page_count: 0,
            book_removed_pending: false,
        }));
        let callback_container = Arc::clone(&container);
        let after_changed = Arc::new(move || {
            Self::publish_book_removal(&callback_level, pos, &callback_container);
        });
        let shared_container: SharedContainer =
            Arc::<SyncMutex<LecternContainer>>::clone(&container);

        Self {
            container_ref: ContainerRef::owned_by_block_entity_with_callback(
                shared_container,
                Arc::clone(&base),
                after_changed,
            ),
            base,
            container,
        }
    }

    /// Runs `onBookItemRemove`'s `resetBookState` once the container lock is released.
    fn publish_book_removal(
        level: &Weak<World>,
        pos: BlockPos,
        container: &SyncMutex<LecternContainer>,
    ) {
        if !mem::take(&mut container.lock().book_removed_pending) {
            return;
        }
        let Some(world) = level.upgrade() else {
            return;
        };
        let state = world.get_block_state(pos);
        if state.get_block() == &vanilla_blocks::LECTERN {
            LecternBlock::reset_book_state(None, &world, pos, state, false);
        }
    }

    /// The lectern's book container, as its menu slot sees it.
    #[must_use]
    pub fn book_container(&self) -> ContainerRef {
        self.container_ref.clone()
    }

    /// Vanilla `getBook`.
    #[must_use]
    pub fn book(&self) -> ItemStack {
        self.container.lock().book[LECTERN_BOOK_SLOT].clone()
    }

    /// Vanilla `hasBook`: whether the stored item has book contents.
    #[must_use]
    pub fn has_book(&self) -> bool {
        self.container.lock().has_book()
    }

    /// Vanilla `getPage`.
    #[must_use]
    pub fn page(&self) -> i32 {
        self.container.lock().page
    }

    /// Vanilla `setBook`.
    pub fn set_book(&self, book: ItemStack) {
        // TODO: Resolve written book components (vanilla `WrittenBookContent.resolveForItem`)
        // once text component resolution against a command source exists.
        {
            let mut container = self.container.lock();
            container.page_count = get_page_count(&book);
            container.book[LECTERN_BOOK_SLOT] = book;
            container.page = 0;
        }
        BlockEntity::set_changed(self);
    }

    /// Vanilla `setPage`: clamps the page and pulses redstone when it changes.
    pub fn set_page(&self, page: i32) {
        let changed = {
            let mut container = self.container.lock();
            let new_page = clamp_page(page, container.page_count);
            let changed = new_page != container.page;
            container.page = new_page;
            changed
        };
        if !changed {
            return;
        }
        BlockEntity::set_changed(self);
        if let Some(world) = self.get_level() {
            let pos = self.get_block_pos();
            LecternBlock::signal_page_change(&world, pos, world.get_block_state(pos));
        }
    }

    /// Vanilla `LecternMenu` take-book button: `removeItemNoUpdate` then `setChanged`.
    #[must_use]
    pub fn take_book(&self) -> ItemStack {
        let id = self.container_ref.container_id();
        let mut guard = ContainerLockGuard::lock_storage(&[&self.container_ref]);
        let book = guard
            .get_mut(id)
            .map_or_else(ItemStack::empty, |container| {
                container.remove_item_no_update(LECTERN_BOOK_SLOT)
            });
        // Notifies the owner, which publishes `onBookItemRemove` once unlocked.
        guard.set_changed(id);
        book
    }

    /// The open page as seen through a guard that already holds the book container.
    ///
    /// Menu callbacks run with their containers locked, so they cannot use [`Self::page`].
    #[must_use]
    pub(crate) fn locked_page(guard: &ContainerLockGuard, book: &ContainerRef) -> Option<i32> {
        guard
            .get_typed::<LecternContainer>(book.container_id())
            .map(|container| container.page)
    }

    /// Vanilla `getRedstoneSignal`.
    #[must_use]
    pub fn redstone_signal(&self) -> i32 {
        let container = self.container.lock();
        let page_progress = if container.page_count > 1 {
            container.page as f32 / (container.page_count as f32 - 1.0)
        } else {
            1.0
        };
        (page_progress * PAGE_PROGRESS_SIGNAL_STEPS).floor() as i32
            + i32::from(container.has_book())
    }
}

impl BlockEntity for LecternBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, state: BlockStateId) {
        if !state.get_value(&BlockStateProperties::HAS_BOOK) {
            return;
        }
        let Some(world) = self.get_level() else {
            return;
        };
        let facing = state.get_value(&BlockStateProperties::HORIZONTAL_FACING);
        let horizontal_offset =
            DVec3::from(facing.offset_vec()) * f64::from(BOOK_DROP_FACING_OFFSET);
        let item_pos = DVec3::new(
            f64::from(pos.x()) + BLOCK_CENTER_OFFSET + horizontal_offset.x,
            f64::from(pos.y()) + BOOK_DROP_HEIGHT,
            f64::from(pos.z()) + BLOCK_CENTER_OFFSET + horizontal_offset.z,
        );
        if let Some(entity) = world.spawn_item(item_pos, self.book()) {
            entity.set_default_pickup_delay();
        }
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        // TODO: Resolve written book components on load (vanilla `resolveBook`).
        let book = nbt
            .compound(BOOK_NBT_KEY)
            .and_then(|item| ItemStack::from_borrowed_compound(&item))
            .unwrap_or_else(ItemStack::empty);
        let mut container = self.container.lock();
        container.page_count = get_page_count(&book);
        container.page = clamp_page(
            nbt.int_value(PAGE_NBT_KEY).unwrap_or(0),
            container.page_count,
        );
        container.book[LECTERN_BOOK_SLOT] = book;
        container.book_removed_pending = false;
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let container = self.container.lock();
        let book = &container.book[LECTERN_BOOK_SLOT];
        if !book.is_empty() {
            nbt.insert(BOOK_NBT_KEY, book.to_nbt_tag_ref());
            nbt.insert(PAGE_NBT_KEY, container.page);
        }
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        // Vanilla lecterns are not `Container`s; hoppers and comparators never see the book.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_page;

    #[test]
    fn page_clamp_matches_vanilla_including_books_without_pages() {
        assert_eq!(clamp_page(5, 3), 2);
        assert_eq!(clamp_page(-2, 3), 0);
        assert_eq!(clamp_page(1, 3), 1);
        assert_eq!(clamp_page(0, 0), -1);
    }
}
