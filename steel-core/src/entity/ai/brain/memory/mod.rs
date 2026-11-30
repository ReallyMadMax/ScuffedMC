//! Typed brain memories (vanilla `world/entity/ai/memory`).

mod codec;
mod entities;
mod global_pos_list;
mod global_pos_set;
mod module_type;
mod nearest_visible;
mod slot;
mod types;
mod value;
mod walk_target;

pub use entities::{
    EntityMemoryValue, ItemEntityHandle, LivingEntityHandle, LivingEntityList, PlayerHandle,
    PlayerList, UuidList,
};
pub use global_pos_list::GlobalPosList;
pub use global_pos_set::GlobalPosSet;
pub use module_type::{MemoryKey, MemoryModuleType};
pub use nearest_visible::NearestVisibleLivingEntities;
pub(in crate::entity::ai::brain) use slot::MemorySlot;
pub(crate) use slot::NEVER_EXPIRE;
pub use types::*;
pub(in crate::entity::ai::brain) use value::ErasedMemoryValue;
pub use value::MemoryValue;
pub use walk_target::WalkTarget;

/// What a memory requirement checks (vanilla `MemoryStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryStatus {
    /// The memory is registered and holds a value.
    ValuePresent,
    /// The memory is registered and holds no value.
    ValueAbsent,
    /// The memory is registered, with or without a value.
    Registered,
}
