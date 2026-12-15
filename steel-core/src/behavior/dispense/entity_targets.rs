//! Vanilla dispenser behaviors that act on entities or spawn them: `BoatDispenseItemBehavior`,
//! `EquipmentDispenseItemBehavior` and `SulfurCubeBlockDispenseItemBehavior`.

use std::sync::Arc;

use glam::DVec3;
use std::mem;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;

use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::{BlockSource, DefaultDispense, DefaultDispenseItemBehavior, Dispensed};
use crate::entity::entities::SulfurCubeEntity;
use crate::entity::{LivingEntity, apply_item_stack_components, create_entity_instance};
use crate::fluid::get_fluid_state;
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `BoatDispenseItemBehavior`: how far past the dispenser's face a boat spawns,
/// before half its width.
const BOAT_FACE_OFFSET: f64 = 0.5625;
/// Vanilla `BoatDispenseItemBehavior`'s vertical step, `1.125F`.
const BOAT_VERTICAL_STEP: f64 = 1.125;
/// Vanilla's lift over water in front, versus over water one block down.
const BOAT_LIFT_IN_WATER: f64 = 1.0;

/// Vanilla `BoatDispenseItemBehavior`: launches a boat onto water in front, or over water
/// one block down; anything else ejects the item.
pub struct BoatDispenseBehavior {
    entity_type: EntityTypeRef,
}

impl BoatDispenseBehavior {
    /// A behavior placing `entity_type`.
    #[must_use]
    pub const fn new(entity_type: EntityTypeRef) -> Self {
        Self { entity_type }
    }
}

impl DefaultDispense for BoatDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world = source.world;
        let direction = source.facing();
        let (step_x, step_y, step_z) = direction.offset();
        let center = source.center();
        let outside = BOAT_FACE_OFFSET + f64::from(self.entity_type.dimensions.width) / 2.0;
        let front = source.pos.relative(direction);
        let lift = if get_fluid_state(world, front).is_water() {
            BOAT_LIFT_IN_WATER
        } else if world.get_block_state(front).get_block().config.is_air
            && get_fluid_state(world, front.below()).is_water()
        {
            0.0
        } else {
            return DefaultDispenseItemBehavior.execute(source, stack);
        };
        let position = DVec3::new(
            center.x + f64::from(step_x) * outside,
            center.y + f64::from(step_y) * BOAT_VERTICAL_STEP + lift,
            center.z + f64::from(step_z) * outside,
        );
        if let Ok(boat) = create_entity_instance(world, self.entity_type, position) {
            if apply_item_stack_components(&boat, &stack, false).is_err() {
                return Dispensed::success(stack);
            }
            boat.set_rotation((direction.to_yaw(), boat.rotation().1));
            if let Err(error) = world.try_add_entity(boat) {
                log::debug!("failed to dispense a boat: {error}");
            }
            stack.shrink(1);
        }
        Dispensed::success(stack)
    }
}

/// Vanilla `EquipmentDispenseItemBehavior`: the default for equippable items.
pub struct EquipmentDispenseBehavior;

impl EquipmentDispenseBehavior {
    /// Vanilla `dispenseEquipment`: puts one of `stack` on the first living entity in front
    /// that a dispenser may equip with it.
    pub fn dispense_equipment(source: &BlockSource<'_>, stack: &mut ItemStack) -> bool {
        let pos = source.pos.relative(source.facing());
        let Some(target) = source
            .world
            .get_entities_in_aabb_matching(
                &WorldAabb::encapsulating_full_blocks(pos, pos),
                |entity| {
                    entity
                        .as_living_entity()
                        .is_some_and(|living| living.can_equip_with_dispenser(stack))
                },
            )
            .into_iter()
            .next()
        else {
            return false;
        };
        let Some(living) = target.as_living_entity() else {
            return false;
        };
        let slot = equipment_slot_for_item(living, stack);
        let equip = stack.split(1);
        let mut previous = ItemStack::empty();
        living.with_equipment_slot_mut(slot, &mut |item| {
            previous = mem::replace(item, equip.clone());
        });
        living.on_equip_item(slot, &previous, &equip);
        if let Some(mob) = target.as_mob() {
            mob.set_guaranteed_drop(slot);
            mob.set_persistence_required();
        }
        true
    }
}

impl DefaultDispense for EquipmentDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        if Self::dispense_equipment(source, &mut stack) {
            return Dispensed::success(stack);
        }
        DefaultDispenseItemBehavior.execute(source, stack)
    }
}

/// Vanilla `LivingEntity.getEquipmentSlotForItem`.
fn equipment_slot_for_item(living: &dyn LivingEntity, stack: &ItemStack) -> EquipmentSlot {
    match stack.get_equippable() {
        Some(equippable) if living.can_use_slot(equippable.slot) => equippable.slot,
        _ => EquipmentSlot::MainHand,
    }
}

/// Vanilla `SulfurCubeBlockDispenseItemBehavior`: the default for swallowable blocks.
pub struct SulfurCubeBlockDispenseBehavior;

impl SulfurCubeBlockDispenseBehavior {
    /// Vanilla `dispenseBlock`: the first sulfur cube at `pos` that swallows one of `stack`.
    pub fn dispense_block(world: &Arc<World>, pos: BlockPos, stack: &mut ItemStack) -> bool {
        for entity in world.get_entities_in_aabb_matching(
            &WorldAabb::encapsulating_full_blocks(pos, pos),
            |entity| entity.downcast_ref::<SulfurCubeEntity>().is_some(),
        ) {
            if let Some(cube) = entity.downcast_ref::<SulfurCubeEntity>()
                && cube.equip_item(stack)
            {
                stack.shrink(1);
                return true;
            }
        }
        false
    }
}

impl DefaultDispense for SulfurCubeBlockDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let pos = source.pos.relative(source.facing());
        if Self::dispense_block(source.world, pos, &mut stack) {
            return Dispensed::success(stack);
        }
        DefaultDispenseItemBehavior.execute(source, stack)
    }
}
