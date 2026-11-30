//! Vanilla `AbstractIllager` and the illagers: pillagers, vindicators, evokers and
//! illusioners. They raid villages, ally with each other and spare baby villagers.

mod evoker;
mod illusioner;
mod pillager;
pub(crate) mod spellcaster;
#[cfg(test)]
mod tests;
mod vindicator;

pub use evoker::EvokerEntity;
pub use illusioner::IllusionerEntity;
pub use pillager::PillagerEntity;
pub use vindicator::VindicatorEntity;

use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};

use crate::entity::{Entity, LivingEntity, Mob};

/// Vanilla `AbstractIllager.canAttack`: never a baby villager.
pub(crate) fn illager_can_attack<M: Mob + ?Sized>(mob: &M, target: &dyn LivingEntity) -> bool {
    // Vanilla `AbstractVillager`; every Steel merchant is one.
    if target.as_merchant().is_some() && target.is_baby() {
        return false;
    }
    mob.mob_can_attack(target)
}

/// Vanilla `AbstractIllager.considersEntityAsAlly`: illager friends, while neither is on a
/// team.
// TODO(teams): vanilla also allies team mates, and needs both to be teamless here.
pub(crate) fn illager_considers_ally(other: &dyn Entity) -> bool {
    REGISTRY
        .entity_types
        .is_in_tag(other.entity_type(), &EntityTypeTag::ILLAGER_FRIENDS)
}
