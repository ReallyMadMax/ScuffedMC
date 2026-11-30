//! Vanilla `ReputationEventType` and `ServerLevel.onReputationEvent`.

/// Something that changes what a villager thinks of an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationEventType {
    /// The entity cured a zombie villager.
    ZombieVillagerCured,
    /// The entity killed an iron golem.
    GolemKilled,
    /// The entity hurt a villager.
    VillagerHurt,
    /// The entity killed a villager.
    VillagerKilled,
    /// The entity traded with the villager.
    Trade,
}
