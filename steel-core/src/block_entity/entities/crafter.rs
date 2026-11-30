//! Crafter block entity.

use std::array::from_fn;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::data_components::vanilla_components::SeededContainerLoot;
use steel_registry::item_stack::ItemStack;
use steel_registry::recipe::CraftingInput;
use steel_registry::vanilla_block_entity_types;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, translations};
use text_components::TextComponent;

use crate::block_entity::randomizable_container::{
    RandomizableContainerStorage, RandomizableSlotRules,
};
use crate::block_entity::{
    BlockEntity, BlockEntityBase, ImplicitComponentGetter, RandomizableContainer,
    container_properties::ContainerProperties,
};
use crate::entity::Entity as _;
use crate::inventory::lock::ContainerRef;
use crate::loot::LootResult;
use crate::nameable::Nameable;
use crate::player::Player;
use crate::world::World;

/// Vanilla `CrafterBlockEntity.CONTAINER_WIDTH`.
pub const CRAFTER_WIDTH: usize = 3;
/// Vanilla `CrafterBlockEntity.CONTAINER_HEIGHT`.
pub const CRAFTER_HEIGHT: usize = 3;
/// Vanilla `CrafterBlockEntity.CONTAINER_SIZE`.
pub const CRAFTER_SLOTS: usize = CRAFTER_WIDTH * CRAFTER_HEIGHT;
/// Vanilla `CrafterBlockEntity.DATA_TRIGGERED`: the data slot after the slot states.
pub const CRAFTER_DATA_TRIGGERED: usize = CRAFTER_SLOTS;
/// Vanilla `CrafterBlockEntity.NUM_DATA`.
pub const CRAFTER_DATA_COUNT: usize = CRAFTER_DATA_TRIGGERED + 1;
/// Vanilla `CrafterBlockEntity.SLOT_DISABLED`, as sent in the slot-state data.
pub const SLOT_DISABLED: i32 = 1;
/// Vanilla `CrafterBlockEntity.SLOT_ENABLED`, as sent in the slot-state data.
pub const SLOT_ENABLED: i32 = 0;
const TRIGGERED_ON: i32 = 1;
const TRIGGERED_OFF: i32 = 0;
const CRAFTING_TICKS_REMAINING_NBT_KEY: &str = "crafting_ticks_remaining";
const DISABLED_SLOTS_NBT_KEY: &str = "disabled_slots";
const TRIGGERED_NBT_KEY: &str = "triggered";

/// Vanilla `CrafterBlockEntity.containerData`: per-slot disabled flags and the
/// triggered flag, shared with open crafter menus.
pub struct CrafterData {
    disabled: [AtomicBool; CRAFTER_SLOTS],
    triggered: AtomicI32,
}

impl CrafterData {
    fn new() -> Self {
        Self {
            disabled: from_fn(|_| AtomicBool::new(false)),
            triggered: AtomicI32::new(TRIGGERED_OFF),
        }
    }

    /// Vanilla `isSlotDisabled`.
    #[must_use]
    pub fn is_slot_disabled(&self, slot: usize) -> bool {
        self.disabled
            .get(slot)
            .is_some_and(|disabled| disabled.load(Ordering::Relaxed))
    }

    fn set_slot_disabled(&self, slot: usize, disabled: bool) {
        if let Some(flag) = self.disabled.get(slot) {
            flag.store(disabled, Ordering::Relaxed);
        }
    }

    /// The value of data slot `index`, as vanilla `ContainerData.get`.
    #[must_use]
    pub fn get(&self, index: usize) -> i32 {
        if index == CRAFTER_DATA_TRIGGERED {
            return self.triggered.load(Ordering::Relaxed);
        }
        if self.is_slot_disabled(index) {
            SLOT_DISABLED
        } else {
            SLOT_ENABLED
        }
    }

    /// Vanilla `isTriggered`.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        self.triggered.load(Ordering::Relaxed) == TRIGGERED_ON
    }
}

/// Vanilla `slotCanBeDisabled`.
fn slot_can_be_disabled(items: &[ItemStack], slot: usize) -> bool {
    items.get(slot).is_some_and(ItemStack::is_empty)
}

/// The crafter's `canPlaceItem` and `setItem` overrides.
pub struct CrafterSlotRules {
    data: Arc<CrafterData>,
}

impl CrafterSlotRules {
    /// Vanilla `smallerStackExist`.
    fn smaller_stack_exists(
        &self,
        items: &[ItemStack],
        base_size: i32,
        base_item: &ItemStack,
        base_slot: usize,
    ) -> bool {
        (base_slot + 1..CRAFTER_SLOTS)
            .filter(|&slot| !self.data.is_slot_disabled(slot))
            .any(|slot| {
                let stack = &items[slot];
                stack.is_empty()
                    || (stack.count() < base_size
                        && ItemStack::is_same_item_same_components(stack, base_item))
            })
    }
}

impl RandomizableSlotRules for CrafterSlotRules {
    const INVENTORY_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/crafter");

    /// Spreads automated inserts so every enabled slot fills evenly.
    fn can_place_item(&self, items: &[ItemStack], slot: usize, _stack: &ItemStack) -> bool {
        let Some(slot_stack) = items.get(slot) else {
            return false;
        };
        if self.data.is_slot_disabled(slot) {
            return false;
        }
        let current_stack_size = slot_stack.count();
        if current_stack_size >= slot_stack.max_stack_size() {
            return false;
        }
        slot_stack.is_empty()
            || !self.smaller_stack_exists(items, current_stack_size, slot_stack, slot)
    }

    /// Setting an item re-enables a disabled slot.
    fn before_set_item(&mut self, items: &[ItemStack], slot: usize) {
        if self.data.is_slot_disabled(slot) && slot_can_be_disabled(items, slot) {
            self.data.set_slot_disabled(slot, false);
        }
    }
}

/// Vanilla `CrafterBlockEntity`.
pub struct CrafterBlockEntity {
    storage: RandomizableContainerStorage<CrafterSlotRules>,
    properties: ContainerProperties,
    data: Arc<CrafterData>,
    crafting_ticks_remaining: AtomicI32,
}

// SAFETY: This Steel-owned key uniquely identifies `CrafterBlockEntity`.
unsafe impl DowncastType for CrafterBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/crafter");
}

impl CrafterBlockEntity {
    /// Creates a crafter, triggered when its block state already is.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        let data = Arc::new(CrafterData::new());
        let crafter = Self {
            storage: RandomizableContainerStorage::with_rules(
                &vanilla_block_entity_types::CRAFTER,
                CRAFTER_SLOTS,
                level,
                pos,
                state,
                CrafterSlotRules {
                    data: Arc::clone(&data),
                },
            ),
            properties: ContainerProperties::default(),
            data,
            crafting_ticks_remaining: AtomicI32::new(0),
        };
        crafter.set_triggered(
            state
                .try_get_value(&BlockStateProperties::TRIGGERED)
                .unwrap_or(false),
        );
        crafter
    }

    /// The crafter's inventory.
    #[must_use]
    pub fn container(&self) -> ContainerRef {
        self.storage.container_ref.clone()
    }

    /// Slot states and the triggered flag, shared with menus.
    #[must_use]
    pub fn data(&self) -> Arc<CrafterData> {
        Arc::clone(&self.data)
    }

    /// Checks the lock and the spectator restriction on unopened loot.
    pub(crate) fn can_open(&self, player: &Player) -> bool {
        (!player.is_spectator() || self.loot_table().is_none()) && self.properties.can_open(player)
    }

    /// Vanilla `setSlotState`: only empty slots can be disabled or re-enabled.
    pub fn set_slot_state(&self, slot: usize, enabled: bool) {
        let can_change = self
            .storage
            .with_items(|items| slot_can_be_disabled(items, slot));
        if can_change {
            self.data.set_slot_disabled(slot, !enabled);
            BlockEntity::set_changed(self);
        }
    }

    /// Vanilla `isSlotDisabled`.
    #[must_use]
    pub fn is_slot_disabled(&self, slot: usize) -> bool {
        self.data.is_slot_disabled(slot)
    }

    /// Vanilla `setTriggered`.
    pub fn set_triggered(&self, triggered: bool) {
        self.data.triggered.store(
            if triggered {
                TRIGGERED_ON
            } else {
                TRIGGERED_OFF
            },
            Ordering::Relaxed,
        );
    }

    /// Vanilla `isTriggered`.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        self.data.is_triggered()
    }

    /// Vanilla `setCraftingTicksRemaining`.
    pub fn set_crafting_ticks_remaining(&self, ticks: i32) {
        self.crafting_ticks_remaining
            .store(ticks, Ordering::Relaxed);
    }

    /// Vanilla `getRedstoneSignal`: occupied or disabled slots.
    #[must_use]
    pub fn redstone_signal(&self) -> i32 {
        self.storage.with_items(|items| {
            items
                .iter()
                .enumerate()
                .filter(|(slot, item)| !item.is_empty() || self.data.is_slot_disabled(*slot))
                .count() as i32
        })
    }

    /// Vanilla `asCraftInput`, over the stored items without unpacking loot.
    #[must_use]
    pub fn craft_input(&self) -> CraftingInput {
        self.storage.with_items(|items| {
            CraftingInput::positioned(CRAFTER_WIDTH, CRAFTER_HEIGHT, items.to_vec()).input
        })
    }

    /// Takes one item from every occupied slot after a craft.
    pub fn consume_ingredients(&self) {
        self.storage.with_items(|items| {
            for item in items.iter_mut().filter(|item| !item.is_empty()) {
                item.shrink(1);
            }
        });
        BlockEntity::set_changed(self);
    }
}

impl BlockEntity for CrafterBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.storage.base
    }

    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        self.properties.load(nbt);
        let view: NbtCompoundView<'_, '_> = nbt.into();
        self.set_crafting_ticks_remaining(
            view.int_value(CRAFTING_TICKS_REMAINING_NBT_KEY)
                .unwrap_or(0),
        );
        self.storage.load_additional(nbt);
        for slot in 0..CRAFTER_SLOTS {
            self.data.set_slot_disabled(slot, false);
        }
        if let Some(disabled_slots) = view.int_array(DISABLED_SLOTS_NBT_KEY) {
            self.storage.with_items(|items| {
                for slot in disabled_slots {
                    if let Ok(slot) = usize::try_from(slot)
                        && slot_can_be_disabled(items, slot)
                    {
                        self.data.set_slot_disabled(slot, true);
                    }
                }
            });
        }
        self.data.triggered.store(
            view.int_value(TRIGGERED_NBT_KEY).unwrap_or(TRIGGERED_OFF),
            Ordering::Relaxed,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.properties.save(nbt);
        nbt.insert(
            CRAFTING_TICKS_REMAINING_NBT_KEY,
            self.crafting_ticks_remaining.load(Ordering::Relaxed),
        );
        self.storage.save_additional(nbt);
        let disabled_slots = (0..CRAFTER_SLOTS)
            .filter(|&slot| self.data.is_slot_disabled(slot))
            .map(|slot| slot as i32)
            .collect();
        nbt.insert(DISABLED_SLOTS_NBT_KEY, NbtTag::IntArray(disabled_slots));
        nbt.insert(TRIGGERED_NBT_KEY, self.data.get(CRAFTER_DATA_TRIGGERED));
    }

    /// Vanilla `serverTick`: clears `crafting` once the craft animation ends.
    fn tick(&self, world: &Arc<World>) {
        let remaining = self.crafting_ticks_remaining.load(Ordering::Relaxed) - 1;
        if remaining < 0 {
            return;
        }
        self.set_crafting_ticks_remaining(remaining);
        if remaining == 0 {
            world.set_block(
                self.get_block_pos(),
                self.get_block_state()
                    .set_value(&BlockStateProperties::CRAFTING, false),
                UpdateFlags::UPDATE_ALL,
            );
        }
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, _state: BlockStateId) {
        self.storage.pre_remove_side_effects(pos);
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        self.properties.apply_components(components);
        self.storage.apply_implicit_components(components);
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        Some(self.storage.container_ref.clone())
    }

    fn as_nameable(&self) -> Option<&dyn Nameable> {
        Some(self)
    }

    fn as_randomizable_container(&self) -> Option<&dyn RandomizableContainer> {
        Some(self)
    }
}

impl RandomizableContainer for CrafterBlockEntity {
    fn loot_table(&self) -> Option<SeededContainerLoot> {
        self.storage.loot_table()
    }

    fn set_loot_table(&self, loot: Option<SeededContainerLoot>) {
        self.storage.set_loot_table(loot);
    }

    fn unpack_loot_table(&self, player: Option<&Player>) -> LootResult<()> {
        self.storage.unpack_loot_table(player)
    }
}

impl Nameable for CrafterBlockEntity {
    fn custom_name(&self) -> Option<TextComponent> {
        self.properties.custom_name()
    }

    fn name(&self) -> TextComponent {
        self.properties
            .custom_name()
            .unwrap_or_else(|| translations::CONTAINER_CRAFTER.msg().component())
    }
}
