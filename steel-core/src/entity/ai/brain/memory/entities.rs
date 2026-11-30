//! Entity references held by brain memories.
//!
//! Vanilla memories hold entities directly (`MemoryModuleType<LivingEntity>`,
//! `MemoryModuleType<List<Player>>`). Memory values need their own keyed
//! downcast types, so Steel wraps the shared allocations in these handles. Like
//! vanilla, equality is entity identity.

use std::ops::Deref;
use std::ptr;
use std::sync::Arc;

use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};
use uuid::Uuid;

use super::value::MemoryValue;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, SharedEntity};
use crate::player::Player;

/// A memory value holding one living entity, as vanilla's
/// `MemoryModuleType<? extends LivingEntity>` bounds do.
pub trait EntityMemoryValue: MemoryValue {
    /// The remembered entity.
    fn shared_entity(&self) -> SharedEntity;
}

/// A shared living entity, the value of vanilla `MemoryModuleType<LivingEntity>`.
#[derive(Clone)]
pub struct LivingEntityHandle(SharedEntity);

impl LivingEntityHandle {
    /// Wraps `entity` if it provides the living capability.
    #[must_use]
    pub fn new(entity: SharedEntity) -> Option<Self> {
        entity.as_living_entity().is_some().then_some(Self(entity))
    }

    /// The shared allocation, for attribution and further sharing.
    #[must_use]
    pub const fn entity(&self) -> &SharedEntity {
        &self.0
    }

    /// The living capability. Always present for handles built by [`Self::new`].
    #[must_use]
    pub fn living(&self) -> Option<&dyn LivingEntity> {
        self.0.as_living_entity()
    }

    /// Whether this handle refers to `other` itself.
    #[must_use]
    pub fn is(&self, other: &dyn Entity) -> bool {
        ptr::addr_eq(Arc::as_ptr(&self.0), ptr::from_ref(other))
    }
}

impl Deref for LivingEntityHandle {
    type Target = dyn Entity;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

impl PartialEq for LivingEntityHandle {
    fn eq(&self, other: &Self) -> bool {
        self.is(other.0.as_ref())
    }
}

impl From<PlayerHandle> for LivingEntityHandle {
    fn from(player: PlayerHandle) -> Self {
        Self(player.0)
    }
}

// SAFETY: The owner-scoped type key uniquely identifies LivingEntityHandle.
unsafe impl DowncastType for LivingEntityHandle {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/living_entity");
}

impl MemoryValue for LivingEntityHandle {}

impl EntityMemoryValue for LivingEntityHandle {
    fn shared_entity(&self) -> SharedEntity {
        Arc::clone(&self.0)
    }
}

/// A shared item entity, the value of vanilla `MemoryModuleType<ItemEntity>`.
#[derive(Clone)]
pub struct ItemEntityHandle(SharedEntity);

impl ItemEntityHandle {
    /// Wraps `entity` if it is an item entity.
    #[must_use]
    pub fn new(entity: SharedEntity) -> Option<Self> {
        entity
            .downcast_ref::<ItemEntity>()
            .is_some()
            .then_some(Self(entity))
    }

    /// The shared allocation.
    #[must_use]
    pub const fn entity(&self) -> &SharedEntity {
        &self.0
    }

    /// The item entity. Always present for handles built by [`Self::new`].
    #[must_use]
    pub fn item(&self) -> Option<&ItemEntity> {
        self.0.downcast_ref::<ItemEntity>()
    }
}

impl PartialEq for ItemEntityHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

// SAFETY: The owner-scoped type key uniquely identifies ItemEntityHandle.
unsafe impl DowncastType for ItemEntityHandle {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/item_entity");
}

impl MemoryValue for ItemEntityHandle {}

/// A shared player, the value of vanilla `MemoryModuleType<Player>`.
#[derive(Clone)]
pub struct PlayerHandle(Arc<Player>);

impl PlayerHandle {
    /// Wraps a player.
    #[must_use]
    pub const fn new(player: Arc<Player>) -> Self {
        Self(player)
    }

    /// The shared player allocation.
    #[must_use]
    pub const fn player(&self) -> &Arc<Player> {
        &self.0
    }

    /// The player as a shared entity, for attribution and entity-typed memories.
    #[must_use]
    pub fn entity(&self) -> SharedEntity {
        Arc::<Player>::clone(&self.0)
    }

    /// Whether this handle refers to `other` itself.
    #[must_use]
    pub fn is(&self, other: &dyn Entity) -> bool {
        ptr::addr_eq(Arc::as_ptr(&self.0), ptr::from_ref(other))
    }
}

impl Deref for PlayerHandle {
    type Target = Player;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl PartialEq for PlayerHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

// SAFETY: The owner-scoped type key uniquely identifies PlayerHandle.
unsafe impl DowncastType for PlayerHandle {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/player");
}

impl MemoryValue for PlayerHandle {}

impl EntityMemoryValue for PlayerHandle {
    fn shared_entity(&self) -> SharedEntity {
        self.entity()
    }
}

/// An ordered list of living entities, the value of vanilla
/// `MemoryModuleType<List<LivingEntity>>`.
#[derive(Clone)]
pub struct LivingEntityList(Arc<[LivingEntityHandle]>);

impl LivingEntityList {
    /// Collects `entities` in order.
    #[must_use]
    pub fn new(entities: Vec<LivingEntityHandle>) -> Self {
        Self(entities.into())
    }

    /// Whether `entity` is in the list.
    #[must_use]
    pub fn contains(&self, entity: &dyn Entity) -> bool {
        self.0.iter().any(|handle| handle.is(entity))
    }
}

impl Deref for LivingEntityList {
    type Target = [LivingEntityHandle];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

// SAFETY: The owner-scoped type key uniquely identifies LivingEntityList.
unsafe impl DowncastType for LivingEntityList {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/living_entity_list");
}

impl MemoryValue for LivingEntityList {
    fn is_empty_collection(&self) -> bool {
        self.0.is_empty()
    }
}

/// An ordered list of players, the value of vanilla `MemoryModuleType<List<Player>>`.
#[derive(Clone)]
pub struct PlayerList(Arc<[PlayerHandle]>);

impl PlayerList {
    /// Collects `players` in order.
    #[must_use]
    pub fn new(players: Vec<PlayerHandle>) -> Self {
        Self(players.into())
    }

    /// Whether `entity` is in the list.
    #[must_use]
    pub fn contains(&self, entity: &dyn Entity) -> bool {
        self.0.iter().any(|handle| handle.is(entity))
    }
}

impl Deref for PlayerList {
    type Target = [PlayerHandle];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

// SAFETY: The owner-scoped type key uniquely identifies PlayerList.
unsafe impl DowncastType for PlayerList {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/player_list");
}

impl MemoryValue for PlayerList {
    fn is_empty_collection(&self) -> bool {
        self.0.is_empty()
    }
}

/// An ordered list of entity UUIDs, the value of vanilla `MemoryModuleType<List<UUID>>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UuidList(Vec<Uuid>);

impl UuidList {
    /// Collects `uuids` in order.
    #[must_use]
    pub const fn new(uuids: Vec<Uuid>) -> Self {
        Self(uuids)
    }

    /// Whether `uuid` is in the list.
    #[must_use]
    pub fn contains(&self, uuid: &Uuid) -> bool {
        self.0.contains(uuid)
    }

    /// Appends `uuid`.
    pub fn push(&mut self, uuid: Uuid) {
        self.0.push(uuid);
    }

    /// Removes and returns the first UUID.
    pub fn remove_first(&mut self) -> Option<Uuid> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }
}

impl Deref for UuidList {
    type Target = [Uuid];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

// SAFETY: The owner-scoped type key uniquely identifies UuidList.
unsafe impl DowncastType for UuidList {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/uuid_list");
}

impl MemoryValue for UuidList {
    fn is_empty_collection(&self) -> bool {
        self.0.is_empty()
    }
}
