//! Shelf block entity.

use std::mem;
use std::sync::{Arc, Weak};

use simdnbt::ToNbtTag as _;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::ItemStackTemplate;
use steel_registry::data_components::DataComponentMap;
use steel_registry::data_components::components::ItemContainerContents;
use steel_registry::data_components::vanilla_components::CONTAINER;
use steel_registry::game_events::GameEventRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_block_entity_types, vanilla_game_events};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

use crate::block_entity::{BlockEntity, BlockEntityBase, ImplicitComponentGetter};
use crate::inventory::container::{Container, load_all_items};
use crate::inventory::lock::{ContainerRef, SharedContainer};
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `ShelfBlockEntity.MAX_ITEMS`.
pub const SHELF_SLOTS: usize = 3;
const ITEMS_NBT_KEY: &str = "Items";
const ITEM_SLOT_NBT_KEY: &str = "Slot";
const ALIGN_ITEMS_TO_BOTTOM_NBT_KEY: &str = "align_items_to_bottom";

struct ShelfContainer {
    items: Vec<ItemStack>,
    align_items_to_bottom: bool,
}

// SAFETY: This Steel-owned key uniquely identifies the independently lockable
// inventory data of a shelf block entity.
unsafe impl DowncastType for ShelfContainer {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/shelf");
}

impl Container for ShelfContainer {
    fn items(&self) -> &[ItemStack] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [ItemStack] {
        &mut self.items
    }

    fn set_changed(&mut self) {}
}

/// Vanilla `ShelfBlockEntity`: three displayed stacks that hoppers can also reach.
pub struct ShelfBlockEntity {
    base: Arc<BlockEntityBase>,
    container: Arc<SyncMutex<ShelfContainer>>,
    container_ref: ContainerRef,
}

// SAFETY: This Steel-owned key uniquely identifies `ShelfBlockEntity`.
unsafe impl DowncastType for ShelfBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/shelf");
}

impl ShelfBlockEntity {
    /// Creates an empty shelf.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        let base = Arc::new(BlockEntityBase::new(
            &vanilla_block_entity_types::SHELF,
            level,
            pos,
            state,
        ));
        let container = Arc::new(SyncMutex::new(ShelfContainer {
            items: vec![ItemStack::empty(); SHELF_SLOTS],
            align_items_to_bottom: false,
        }));
        let shared_container: SharedContainer = Arc::<SyncMutex<ShelfContainer>>::clone(&container);
        // Container writes (hoppers) go through vanilla's no-argument `setChanged`,
        // which reports `BLOCK_ACTIVATE`; the owner already marked the entity dirty.
        let callback_base = Arc::clone(&base);
        let after_changed = Arc::new(move || {
            Self::publish_change(&callback_base, Some(&vanilla_game_events::BLOCK_ACTIVATE));
        });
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

    /// The stack in `slot`.
    #[must_use]
    pub fn item(&self, slot: usize) -> ItemStack {
        self.container
            .lock()
            .items
            .get(slot)
            .cloned()
            .unwrap_or_else(ItemStack::empty)
    }

    /// Whether item models render against the bottom of the shelf.
    #[must_use]
    pub fn align_items_to_bottom(&self) -> bool {
        self.container.lock().align_items_to_bottom
    }

    /// Vanilla `swapItemNoUpdate`: stores `held` in `slot` and returns what was there.
    #[must_use]
    pub fn swap_item_no_update(&self, slot: usize, held: ItemStack) -> ItemStack {
        let mut container = self.container.lock();
        let Some(stored) = container.items.get_mut(slot) else {
            return held;
        };
        mem::replace(stored, held)
    }

    /// Vanilla `setChanged(event)`: marks the shelf dirty, optionally reports a game
    /// event, and resends the shelf to clients.
    pub fn set_changed_with_event(&self, event: Option<GameEventRef>) {
        self.base.set_changed();
        Self::publish_change(&self.base, event);
    }

    fn publish_change(base: &BlockEntityBase, event: Option<GameEventRef>) {
        let Some(world) = base.level() else {
            return;
        };
        let pos = base.pos();
        if let Some(event) = event {
            world.game_event(
                event,
                pos,
                &GameEventContext::new(None, Some(base.block_state())),
            );
        }
        world.send_block_updated(pos);
    }

    fn save_items(container: &ShelfContainer, nbt: &mut NbtCompound) {
        let mut items = Vec::new();
        for (slot, item) in container.items.iter().enumerate() {
            if item.is_empty() {
                continue;
            }
            if let NbtTag::Compound(mut item_nbt) = item.clone().to_nbt_tag() {
                item_nbt.insert(ITEM_SLOT_NBT_KEY, slot as i8);
                items.push(item_nbt);
            }
        }
        // Vanilla saves the list even when empty.
        nbt.insert(ITEMS_NBT_KEY, NbtList::Compound(items));
        nbt.insert(
            ALIGN_ITEMS_TO_BOTTOM_NBT_KEY,
            i8::from(container.align_items_to_bottom),
        );
    }
}

impl BlockEntity for ShelfBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        let mut container = self.container.lock();
        container.items.fill_with(ItemStack::empty);
        load_all_items(nbt, &mut container.items);
        container.align_items_to_bottom = nbt
            .byte_value(ALIGN_ITEMS_TO_BOTTOM_NBT_KEY)
            .is_some_and(|value| value != 0);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        Self::save_items(&self.container.lock(), nbt);
    }

    /// Vanilla `getUpdateTag`: clients render the stored items.
    fn get_update_tag(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        Self::save_items(&self.container.lock(), &mut nbt);
        Some(nbt)
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, _state: BlockStateId) {
        let items = mem::replace(
            &mut self.container.lock().items,
            vec![ItemStack::empty(); SHELF_SLOTS],
        );
        let Some(world) = self.get_level() else {
            return;
        };
        for item in items {
            world.drop_item_stack(pos, item);
        }
    }

    fn collect_implicit_components(&self, components: &mut DataComponentMap) {
        let container = self.container.lock();
        // Vanilla `ItemContainerContents.fromItems` drops trailing empty slots.
        let used = container
            .items
            .iter()
            .rposition(|item| !item.is_empty())
            .map_or(0, |last| last + 1);
        let contents = container.items[..used]
            .iter()
            .map(|item| {
                if item.is_empty() {
                    Ok(None)
                } else {
                    ItemStackTemplate::from_stack(item).map(Some)
                }
            })
            .collect::<Result<Vec<_>, _>>()
            .and_then(ItemContainerContents::new);
        match contents {
            Ok(contents) => components.set(CONTAINER, Some(contents)),
            Err(error) => log::warn!("Shelf items cannot become a component: {error}"),
        }
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        let contents = components
            .get(CONTAINER)
            .unwrap_or_else(ItemContainerContents::empty);
        let mut container = self.container.lock();
        container.items.fill_with(ItemStack::empty);
        for (slot, item) in container.items.iter_mut().zip(contents.items()) {
            *slot = item
                .as_ref()
                .map_or_else(ItemStack::empty, ItemStackTemplate::create);
        }
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        Some(self.container_ref.clone())
    }
}
