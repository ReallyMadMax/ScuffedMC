use steel_utils::BlockPos;

use crate::inventory::lock::ContainerId;

use super::LivingEntity;

/// A living entity that can open containers (vanilla `ContainerUser`).
pub trait ContainerUser: LivingEntity {
    /// Whether this entity has the container half at `pos` open (vanilla
    /// `hasContainerOpen`). Steel identifies the half by its inventory's
    /// `ContainerId` where vanilla passes the half's openers counter.
    fn has_container_open_for(&self, container: ContainerId, pos: BlockPos) -> bool;

    /// Maximum distance this entity can interact with a container.
    fn container_interaction_range(&self) -> f64;
}
