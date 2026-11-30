//! Vanilla `ItemCost`: what a merchant asks for in one payment slot.

use std::io::{self, Cursor, Write};

use crate::data_component_predicate::DataComponentExactPredicate;
use crate::data_components::{
    Component, ComponentData, ComponentEntryRef, DataComponentPatch, DataComponentType,
};
use crate::item_stack::ItemStack;
use crate::items::ItemRef;
use crate::{REGISTRY, RegistryEntry as _, RegistryExt as _};
use simdnbt::borrow::NbtCompound as BorrowedNbtCompound;
use simdnbt::owned::NbtCompound;
use steel_utils::codec::VarInt;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::serial::{ReadFrom, WriteTo};
use steel_utils::{DowncastType, Identifier};

const ID_TAG: &str = "id";
const COUNT_TAG: &str = "count";
const COMPONENTS_TAG: &str = "components";
/// Vanilla `ItemCost.CODEC`'s `count` default.
const DEFAULT_COUNT: i32 = 1;

/// An item, a count and the exact components a payment must have.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemCost {
    item: ItemRef,
    count: i32,
    components: DataComponentExactPredicate,
    item_stack: ItemStack,
}

impl ItemCost {
    /// A cost of `count` of `item` carrying at least the `components`.
    #[must_use]
    pub fn new(item: ItemRef, count: i32, components: DataComponentExactPredicate) -> Self {
        let mut patch = DataComponentPatch::new();
        for (entry, value) in components.values() {
            patch.set_raw(entry.key.clone(), value.clone());
        }
        let item_stack = ItemStack::with_count_and_patch(item, count, patch);
        Self {
            item,
            count,
            components,
            item_stack,
        }
    }

    /// A cost of `count` of `item` with no component requirements.
    #[must_use]
    pub fn of(item: ItemRef, count: i32) -> Self {
        Self::new(item, count, DataComponentExactPredicate::EMPTY)
    }

    /// The required item.
    #[must_use]
    pub const fn item(&self) -> ItemRef {
        self.item
    }

    /// The base count, before the offer's demand and special price.
    #[must_use]
    pub const fn count(&self) -> i32 {
        self.count
    }

    /// The exact components a payment must carry.
    #[must_use]
    pub const fn components(&self) -> &DataComponentExactPredicate {
        &self.components
    }

    /// The stack shown for this cost: the item, count and required components.
    #[must_use]
    pub const fn item_stack(&self) -> &ItemStack {
        &self.item_stack
    }

    /// Whether `stack` is the right item with the required components; the count is
    /// checked by the offer.
    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        stack.is(self.item) && self.components.matches(stack)
    }

    /// Vanilla `ItemCost.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(ID_TAG, self.item.key.to_string());
        nbt.insert(COUNT_TAG, self.count);
        if !self.components.is_empty() {
            nbt.insert(COMPONENTS_TAG, self.components.to_nbt_value());
        }
        nbt
    }

    /// Vanilla `ItemCost.CODEC` decoding; `None` for an unknown item, a non-positive
    /// count or invalid components.
    #[must_use]
    pub fn from_nbt(nbt: &BorrowedNbtCompound<'_, '_>) -> Option<Self> {
        let id = nbt.string(ID_TAG)?.to_str().parse::<Identifier>().ok()?;
        let item = REGISTRY.items.by_key(&id)?;
        let count = nbt.int_value(COUNT_TAG).unwrap_or(DEFAULT_COUNT);
        if count <= 0 {
            return None;
        }
        let components = match nbt.get(COMPONENTS_TAG) {
            Some(tag) => DataComponentExactPredicate::from_owned_nbt(&tag.to_owned())?,
            None => DataComponentExactPredicate::EMPTY,
        };
        Some(Self::new(item, count, components))
    }
}

impl WriteTo for ItemCost {
    /// Vanilla `ItemCost.STREAM_CODEC`.
    fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        VarInt(self.item.id() as i32).write(writer)?;
        VarInt(self.count).write(writer)?;
        self.components.write(writer)
    }
}

impl ReadFrom for ItemCost {
    fn read(data: &mut Cursor<&[u8]>) -> io::Result<Self> {
        let id = VarInt::read(data)?.0;
        let item = usize::try_from(id)
            .ok()
            .and_then(|id| REGISTRY.items.by_id(id))
            .ok_or_else(|| io::Error::other(format!("unknown item id {id}")))?;
        let count = VarInt::read(data)?.0;
        let components = DataComponentExactPredicate::read(data)?;
        Ok(Self::new(item, count, components))
    }
}

/// One exact component value for a generated trade cost.
///
/// # Panics
/// Panics when the component is not registered; generated vanilla data only names
/// registered components.
#[must_use]
pub fn exact_component<T: Component + DowncastType>(
    component: DataComponentType<T>,
    value: T,
) -> (ComponentEntryRef, ComponentData) {
    let Some(entry) = REGISTRY.data_components.by_key(component.key()) else {
        panic!("trade cost component {} is not registered", component.key());
    };
    (entry, ComponentData::new(value))
}

/// The exact component predicate of a generated trade cost.
///
/// # Panics
/// Panics when the values cannot persist; generated vanilla data never does that.
#[must_use]
pub fn exact_components(
    values: Vec<(ComponentEntryRef, ComponentData)>,
) -> DataComponentExactPredicate {
    let Some(predicate) = DataComponentExactPredicate::new(values) else {
        panic!("generated trade cost components must persist");
    };
    predicate
}
