use std::fmt::{self, Debug, Formatter};
use std::hash::{Hash, Hasher};
use std::ptr;

use simdnbt::borrow::NbtTag as BorrowedNbtTag;
use simdnbt::owned::NbtTag;
use steel_utils::{Downcast as _, Identifier};

use super::codec::MemoryCodec;
use super::value::{ErasedMemoryValue, MemoryValue};

/// A typed memory slot kind, identified like vanilla's `MemoryModuleType` registry entries.
///
/// Instances must be `static` items: a brain keys its slots by the address of the
/// memory module type, matching vanilla's identity-keyed memory map.
pub struct MemoryModuleType<T: MemoryValue> {
    id: Identifier,
    codec: Option<MemoryCodec<T>>,
}

impl<T: MemoryValue> MemoryModuleType<T> {
    /// A memory that is never saved.
    #[must_use]
    pub const fn new(id: Identifier) -> Self {
        Self { id, codec: None }
    }

    /// A memory saved with the entity through `codec`.
    #[must_use]
    pub const fn serializable(id: Identifier, codec: MemoryCodec<T>) -> Self {
        Self {
            id,
            codec: Some(codec),
        }
    }

    /// The registry identifier, e.g. `minecraft:attack_target`.
    #[must_use]
    pub const fn id(&self) -> &Identifier {
        &self.id
    }

    /// Whether this memory is saved with the entity.
    #[must_use]
    pub const fn can_serialize(&self) -> bool {
        self.codec.is_some()
    }

    /// The type-erased key brains index this memory by.
    #[must_use]
    pub const fn key(&'static self) -> MemoryKey {
        MemoryKey(self)
    }
}

/// Type-erased access to a [`MemoryModuleType`] for brain bookkeeping and NBT.
pub(in crate::entity::ai::brain) trait ErasedMemoryModuleType:
    Send + Sync
{
    fn id(&self) -> &Identifier;

    fn can_serialize(&self) -> bool;

    /// Encodes `value`, or returns `None` for memories without a codec.
    fn encode(&self, value: &dyn ErasedMemoryValue) -> Option<NbtTag>;

    /// Decodes a saved value, or returns `None` when the tag does not parse.
    fn decode(&self, tag: &BorrowedNbtTag<'_, '_>) -> Option<Box<dyn ErasedMemoryValue>>;
}

impl<T: MemoryValue> ErasedMemoryModuleType for MemoryModuleType<T> {
    fn id(&self) -> &Identifier {
        &self.id
    }

    fn can_serialize(&self) -> bool {
        self.codec.is_some()
    }

    fn encode(&self, value: &dyn ErasedMemoryValue) -> Option<NbtTag> {
        let codec = self.codec.as_ref()?;
        Some((codec.encode)(value.downcast_ref::<T>()?))
    }

    fn decode(&self, tag: &BorrowedNbtTag<'_, '_>) -> Option<Box<dyn ErasedMemoryValue>> {
        let codec = self.codec.as_ref()?;
        let value: Box<dyn ErasedMemoryValue> = Box::new((codec.decode)(tag)?);
        Some(value)
    }
}

/// Identity of one [`MemoryModuleType`] static, independent of its value type.
#[derive(Clone, Copy)]
pub struct MemoryKey(&'static dyn ErasedMemoryModuleType);

impl MemoryKey {
    /// The registry identifier of the keyed memory.
    #[must_use]
    pub fn id(self) -> &'static Identifier {
        self.0.id()
    }

    /// Whether the keyed memory is saved with the entity.
    #[must_use]
    pub fn can_serialize(self) -> bool {
        self.0.can_serialize()
    }

    pub(in crate::entity::ai::brain) fn module_type(self) -> &'static dyn ErasedMemoryModuleType {
        self.0
    }

    fn address(self) -> *const () {
        ptr::from_ref(self.0).cast()
    }
}

impl PartialEq for MemoryKey {
    fn eq(&self, other: &Self) -> bool {
        self.address() == other.address()
    }
}

impl Eq for MemoryKey {}

impl Hash for MemoryKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.address().hash(state);
    }
}

impl Debug for MemoryKey {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "MemoryKey({})", self.id())
    }
}

impl<T: MemoryValue> From<&'static MemoryModuleType<T>> for MemoryKey {
    fn from(memory: &'static MemoryModuleType<T>) -> Self {
        memory.key()
    }
}
