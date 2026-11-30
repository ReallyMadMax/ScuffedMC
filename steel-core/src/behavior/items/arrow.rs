//! Arrow item behaviors (`ArrowItem`, `SpectralArrowItem`).
//!
//! Dispensers fire them as pickable arrows; bows and crossbows use `createArrow`.

use std::sync::Arc;

use glam::DVec3;
use steel_macros::item_behavior;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entities;
use steel_utils::Direction;

use super::ProjectileItem;
use crate::behavior::item::ItemBehavior;
use crate::entity::entities::{ArrowEntity, SpectralArrowEntity};
use crate::entity::{
    AbstractArrow as _, ArrowPickup, Projectile as _, SharedEntity, next_entity_id,
};
use crate::world::World;

/// Eye-height offset vanilla `AbstractArrow(EntityType, LivingEntity, ...)` spawns at.
const OWNER_EYE_OFFSET: f64 = 0.1_f32 as f64;

/// Vanilla `ArrowItem.createArrow`: the arrow a bow, crossbow or mob fires for `stack`.
pub trait ArrowItemBehavior: Send + Sync {
    /// Creates the arrow at `owner`'s eyes, owned by it and carrying one of `stack`.
    fn create_arrow(
        &self,
        world: &Arc<World>,
        stack: &ItemStack,
        owner: &SharedEntity,
        fired_from_weapon: Option<&ItemStack>,
    ) -> SharedEntity;
}

/// The spawn position of an arrow fired by `owner`.
fn owner_arrow_position(owner: &SharedEntity) -> DVec3 {
    let position = owner.position();
    DVec3::new(position.x, owner.get_eye_y() - OWNER_EYE_OFFSET, position.z)
}

/// Vanilla `ArrowItem.createArrow`, shared by `TippedArrowItem`.
pub(super) fn owned_arrow(
    world: &Arc<World>,
    stack: &ItemStack,
    owner: &SharedEntity,
    fired_from_weapon: Option<&ItemStack>,
) -> SharedEntity {
    let arrow = ArrowEntity::with_pickup_item(
        &vanilla_entities::ARROW,
        next_entity_id(),
        owner_arrow_position(owner),
        Arc::downgrade(world),
        &stack.copy_with_count(1),
        fired_from_weapon,
    );
    arrow.set_owner_entity(Some(owner));
    Arc::new(arrow)
}

/// Behavior for the arrow item.
#[item_behavior(class = "ArrowItem")]
pub struct ArrowItem;

impl ItemBehavior for ArrowItem {
    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn as_arrow_item(&self) -> Option<&dyn ArrowItemBehavior> {
        Some(self)
    }
}

impl ArrowItemBehavior for ArrowItem {
    fn create_arrow(
        &self,
        world: &Arc<World>,
        stack: &ItemStack,
        owner: &SharedEntity,
        fired_from_weapon: Option<&ItemStack>,
    ) -> SharedEntity {
        owned_arrow(world, stack, owner, fired_from_weapon)
    }
}

impl ProjectileItem for ArrowItem {
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        _direction: Direction,
    ) -> SharedEntity {
        dispensed_arrow(world, position, stack)
    }
}

/// Vanilla `ArrowItem.asProjectile`, shared by `TippedArrowItem`: a pickable arrow
/// carrying one of `stack`.
pub(super) fn dispensed_arrow(
    world: &Arc<World>,
    position: DVec3,
    stack: &ItemStack,
) -> SharedEntity {
    let arrow = ArrowEntity::with_pickup_item(
        &vanilla_entities::ARROW,
        next_entity_id(),
        position,
        Arc::downgrade(world),
        &stack.copy_with_count(1),
        None,
    );
    arrow.set_pickup(ArrowPickup::Allowed);
    Arc::new(arrow)
}

/// Behavior for the spectral arrow item.
#[item_behavior(class = "SpectralArrowItem")]
pub struct SpectralArrowItem;

impl ItemBehavior for SpectralArrowItem {
    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn as_arrow_item(&self) -> Option<&dyn ArrowItemBehavior> {
        Some(self)
    }
}

impl ArrowItemBehavior for SpectralArrowItem {
    fn create_arrow(
        &self,
        world: &Arc<World>,
        stack: &ItemStack,
        owner: &SharedEntity,
        fired_from_weapon: Option<&ItemStack>,
    ) -> SharedEntity {
        let arrow = SpectralArrowEntity::with_pickup_item(
            &vanilla_entities::SPECTRAL_ARROW,
            next_entity_id(),
            owner_arrow_position(owner),
            Arc::downgrade(world),
            &stack.copy_with_count(1),
            fired_from_weapon,
        );
        arrow.set_owner_entity(Some(owner));
        Arc::new(arrow)
    }
}

impl ProjectileItem for SpectralArrowItem {
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        _direction: Direction,
    ) -> SharedEntity {
        let arrow = SpectralArrowEntity::with_pickup_item(
            &vanilla_entities::SPECTRAL_ARROW,
            next_entity_id(),
            position,
            Arc::downgrade(world),
            &stack.copy_with_count(1),
            None,
        );
        arrow.set_pickup(ArrowPickup::Allowed);
        Arc::new(arrow)
    }
}
