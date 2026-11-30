//! Vanilla `OwnableEntity`: an entity that may belong to a living owner.

use super::{Entity, EntityReference, SharedEntity};

/// Vanilla `OwnableEntity`.
pub trait OwnableEntity: Entity {
    /// The owner, as saved, whether or not it is loaded.
    fn owner_reference(&self) -> Option<EntityReference>;

    /// Vanilla `getOwner`: the owner, when it is a loaded living entity of this domain.
    fn owner(&self) -> Option<SharedEntity> {
        let world = self.level();
        self.owner_reference()?
            .resolve(world.as_deref())
            .filter(|owner| owner.is_living_entity())
    }

    /// Vanilla `getRootOwner`: the owner of the owner, and so on, up to the first owner
    /// that is not itself owned; none when the chain loops.
    fn root_owner(&self) -> Option<SharedEntity> {
        let mut seen = vec![self.id()];
        let mut owner = self.owner()?;
        while let Some(ownable) = owner.as_ownable_entity() {
            let owners_owner = ownable.owner()?;
            if seen.contains(&owners_owner.id()) {
                return None;
            }
            seen.push(owner.id());
            owner = owners_owner;
        }
        Some(owner)
    }
}
