//! Vanilla `LivingEntity` active item use for non-player living entities: a mob raises
//! an item, holds it for its use duration and finishes it, as a wandering trader
//! drinks a potion.
//!
//! Players keep their own path in [`crate::player::Player`], which also handles
//! releasing items and cooldowns.

use steel_registry::item_stack::ItemStack;
use steel_utils::types::InteractionHand;

use crate::behavior::ITEM_BEHAVIORS;
use crate::entity::{LivingEntity, LivingEntityRef, SharedEntity, kinetic_weapon};
use crate::inventory::equipment::EquipmentSlot;

/// Vanilla `LivingEntity.LIVING_ENTITY_FLAG_IS_USING`.
const LIVING_ENTITY_FLAG_IS_USING: i8 = 1;
/// Vanilla `LivingEntity.LIVING_ENTITY_FLAG_OFF_HAND`.
const LIVING_ENTITY_FLAG_OFF_HAND: i8 = 2;

fn item_in_hand(entity: &dyn LivingEntity, hand: InteractionHand) -> ItemStack {
    let mut item = ItemStack::empty();
    entity.with_equipment_slot(EquipmentSlot::from(hand), &mut |stack| {
        item = stack.clone();
    });
    item
}

/// Vanilla `LivingEntity.startUsingItem`: starts using the item in `hand`.
// TODO: Emit vanilla's `item_interact_start` vibration, which the player path skips too.
pub(crate) fn start_using_item(entity: &dyn LivingEntity, hand: InteractionHand) {
    let item = item_in_hand(entity, hand);
    if item.is_empty() || entity.living_base().is_using_item() {
        return;
    }
    let duration = ITEM_BEHAVIORS
        .get_behavior(item.item())
        .get_use_duration(&item, entity);
    if !entity.living_base().start_using_item(hand, &item, duration) {
        return;
    }
    if let Some(data) = entity.living_synced_data() {
        data.set_living_entity_flag(LIVING_ENTITY_FLAG_IS_USING, true);
        data.set_living_entity_flag(
            LIVING_ENTITY_FLAG_OFF_HAND,
            hand == InteractionHand::OffHand,
        );
    }
}

/// Vanilla `LivingEntity.stopUsingItem`.
pub(crate) fn stop_using_item(entity: &dyn LivingEntity) {
    entity.living_base().stop_using_item();
    if let Some(data) = entity.living_synced_data() {
        data.set_living_entity_flag(LIVING_ENTITY_FLAG_IS_USING, false);
    }
}

/// Vanilla `LivingEntity.updatingUsingItem`: ticks the used item, finishing it once
/// its time is up, or stops when the hand no longer holds it.
pub(crate) fn tick_using_item(entity: &dyn LivingEntity, shared: &SharedEntity) {
    let Some(active) = entity.living_base().active_item_use() else {
        return;
    };
    let hand = active.hand();
    let mut item = item_in_hand(entity, hand);
    if item.item() != active.item() {
        stop_using_item(entity);
        return;
    }
    let Some(world) = entity.level() else {
        return;
    };
    let Some(user) = LivingEntityRef::new(shared) else {
        return;
    };
    let behavior = ITEM_BEHAVIORS.get_behavior(item.item());
    kinetic_weapon::on_use_tick(
        &world,
        user,
        &mut item,
        hand,
        active.remaining_ticks(),
        behavior,
    );
    let use_on_release = behavior.use_on_release(&item);
    entity.with_equipment_slot_mut(EquipmentSlot::from(hand), &mut |stack| {
        *stack = item.clone();
    });

    let Some(current) = entity.living_base().decrement_active_item_use() else {
        return;
    };
    if current.remaining_ticks() != 0 || use_on_release {
        return;
    }
    // Vanilla `completeUsingItem`.
    if item.is_empty() {
        return;
    }
    let result = behavior.finish_using(&mut item, &world, user);
    entity.with_equipment_slot_mut(EquipmentSlot::from(hand), &mut |stack| {
        *stack = result.clone();
    });
    stop_using_item(entity);
}

/// Vanilla `LivingEntity.releaseUsingItem`: lets go of the used item (a crossbow keeps
/// ticking once more, since it acts on release), then stops using it.
pub(crate) fn release_using_item(entity: &dyn LivingEntity, shared: &SharedEntity) {
    if let Some(active) = entity.living_base().active_item_use() {
        let hand = active.hand();
        let mut item = item_in_hand(entity, hand);
        if !item.is_empty()
            && item.item() == active.item()
            && let Some(world) = entity.level()
        {
            let behavior = ITEM_BEHAVIORS.get_behavior(item.item());
            if let Some(user) = LivingEntityRef::new(shared) {
                let _ = behavior.release_using(&mut item, &world, user, active.remaining_ticks());
            }
            entity.with_equipment_slot_mut(EquipmentSlot::from(hand), &mut |stack| {
                *stack = item.clone();
            });
            if behavior.use_on_release(&item) {
                tick_using_item(entity, shared);
            }
        }
    }
    stop_using_item(entity);
}
