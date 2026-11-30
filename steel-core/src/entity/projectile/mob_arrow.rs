//! The mob side of vanilla `ProjectileUtil`: which hand holds a weapon and the arrow a
//! mob fires from it.

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_utils::types::InteractionHand;

use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::ArrowItem;
use crate::enchantment_helper;
use crate::entity::{AbstractArrow, LivingEntity, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `ProjectileUtil.getWeaponHoldingHand`: the main hand when it holds `weapon`,
/// otherwise the off hand.
#[must_use]
pub fn get_weapon_holding_hand(mob: &dyn LivingEntity, weapon: ItemRef) -> InteractionHand {
    let mut in_main_hand = false;
    mob.with_equipment_slot(EquipmentSlot::MainHand, &mut |stack| {
        in_main_hand = stack.is(weapon);
    });
    if in_main_hand {
        InteractionHand::MainHand
    } else {
        InteractionHand::OffHand
    }
}

/// Vanilla `ProjectileUtil.getMobArrow`: the arrow `mob` fires for `projectile` (a plain
/// arrow unless it is an arrow item), with its damage set from the draw `power`.
#[must_use]
pub fn get_mob_arrow(
    world: &Arc<World>,
    mob: &SharedEntity,
    projectile: &ItemStack,
    power: f32,
    fired_from_weapon: Option<&ItemStack>,
) -> SharedEntity {
    let behavior = ITEM_BEHAVIORS.get_behavior(projectile.item());
    let arrow_item = behavior.as_arrow_item().unwrap_or(&ArrowItem);
    let arrow = arrow_item.create_arrow(world, projectile, mob, fired_from_weapon);
    if let Some(abstract_arrow) = arrow.as_abstract_arrow() {
        abstract_arrow.set_base_damage_from_mob(power);
    }
    arrow
}

/// Vanilla `Projectile.applyOnProjectileSpawned`: the `projectile_spawned` enchantment
/// effects of the fired `pickup` stack, then of the arrow's weapon when it is a
/// different item (a flame bow sets its arrows alight).
pub(crate) fn apply_on_projectile_spawned(
    world: &World,
    projectile: &SharedEntity,
    pickup: &ItemStack,
    owner: Option<&SharedEntity>,
) {
    let mut pickup = pickup.clone();
    enchantment_helper::on_projectile_spawned(world, &mut pickup, projectile.as_ref(), owner);
    let Some(mut weapon) = projectile
        .as_abstract_arrow()
        .and_then(AbstractArrow::weapon_item)
        .filter(|weapon| !weapon.is_empty() && weapon.item() != pickup.item())
    else {
        return;
    };
    // TODO: vanilla passes `arrow::onItemBreak` for a weapon broken by the effect.
    enchantment_helper::on_projectile_spawned(world, &mut weapon, projectile.as_ref(), owner);
}
