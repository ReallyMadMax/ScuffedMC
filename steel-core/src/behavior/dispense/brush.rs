//! Vanilla's `BRUSH` dispenser behavior: brushes a scute off an armadillo in front of the
//! dispenser.

use steel_registry::item_stack::ItemStack;
use steel_utils::{Downcast as _, WorldAabb};

use super::world_effects::play_optional_sound;
use super::{BlockSource, DefaultDispense, Dispensed};
use crate::entity::entities::ArmadilloEntity;

/// Vanilla wears a dispensed brush this much per scute.
const BRUSH_DAMAGE: i32 = 16;

/// Vanilla's anonymous `BRUSH` `OptionalDispenseItemBehavior`.
pub struct BrushDispenseBehavior;

impl DefaultDispense for BrushDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let target = source.pos.relative(source.facing());
        let armadillos = source.world.get_entities_of_class_matching(
            &WorldAabb::encapsulating_full_blocks(target, target),
            |entity| entity.downcast_ref::<ArmadilloEntity>().is_some() && !entity.is_spectator(),
        );
        for armadillo in &armadillos {
            let Some(armadillo) = armadillo.downcast_ref::<ArmadilloEntity>() else {
                continue;
            };
            if armadillo.brush_off_scute(None, &stack) {
                stack.hurt_and_break(BRUSH_DAMAGE, false);
                return Dispensed::success(stack);
            }
        }
        Dispensed {
            remaining: stack,
            success: false,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}
