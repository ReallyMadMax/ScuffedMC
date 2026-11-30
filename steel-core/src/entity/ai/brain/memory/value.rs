use glam::DVec3;
use steel_utils::{BlockPos, DowncastType, ErasedType, GlobalPos};
use uuid::Uuid;

/// A value a brain memory can hold.
///
/// Brains store values type-erased and recover them through keyed downcasting, so
/// every value type needs a unique [`DowncastType`] key.
pub trait MemoryValue: DowncastType + Clone + Send + Sync + 'static {
    /// Whether this value is an empty collection. Vanilla `Brain.setMemory` stores an
    /// empty collection as an absent memory.
    fn is_empty_collection(&self) -> bool {
        false
    }
}

/// Object-safe storage for any [`MemoryValue`].
pub(in crate::entity::ai::brain) trait ErasedMemoryValue:
    ErasedType + Send + Sync
{
    fn clone_value(&self) -> Box<dyn ErasedMemoryValue>;
}

impl<T: MemoryValue> ErasedMemoryValue for T {
    fn clone_value(&self) -> Box<dyn ErasedMemoryValue> {
        Box::new(self.clone())
    }
}

impl MemoryValue for () {}
impl MemoryValue for bool {}
impl MemoryValue for i32 {}
impl MemoryValue for i64 {}
impl MemoryValue for Uuid {}
impl MemoryValue for BlockPos {}
impl MemoryValue for GlobalPos {}
impl MemoryValue for DVec3 {}
