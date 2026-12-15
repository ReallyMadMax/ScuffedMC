//! Vanilla dispenser behaviors that act on the block in front: `FlintAndSteelDispenseItemBehavior`
//! and `ShulkerBoxDispenseBehavior`.

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_game_events};
use steel_utils::Direction;
use steel_utils::types::UpdateFlags;

use super::world_effects::play_optional_sound;
use super::{BlockSource, DefaultDispense, Dispensed};
use crate::behavior::BlockPlaceContext;
use crate::behavior::blocks::{FireBlock, TntBlock};
use crate::behavior::items::BlockItem;
use crate::behavior::items::flint_and_steel::can_light;
use crate::world::game_event::GameEventContext;

/// Vanilla `FlintAndSteelDispenseItemBehavior`: lights a fire, a campfire or candle, or TNT
/// in front, wearing the flint and steel on success.
pub struct FlintAndSteelDispenseBehavior;

impl DefaultDispense for FlintAndSteelDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world = source.world;
        let direction = source.facing();
        let target = source.pos.relative(direction);
        let state = world.get_block_state(target);
        let success = if FireBlock::can_be_placed_at(world, target, direction) {
            world.set_block(
                target,
                FireBlock::get_state(world.as_ref(), target),
                UpdateFlags::UPDATE_ALL,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_PLACE,
                target,
                &GameEventContext::new(None, None),
            );
            true
        } else if can_light(state) {
            world.set_block(
                target,
                state.set_value(&BlockStateProperties::LIT, true),
                UpdateFlags::UPDATE_ALL,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_CHANGE,
                target,
                &GameEventContext::new(None, None),
            );
            true
        } else if state.get_block() == &vanilla_blocks::TNT {
            let primed = TntBlock::prime(world, target);
            if primed {
                let _ = world.remove_block(target, false);
            }
            primed
        } else {
            false
        };
        if success {
            let _ = stack.hurt_and_break(1, false);
        }
        Dispensed {
            remaining: stack,
            success,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}

/// Vanilla `ShulkerBoxDispenseBehavior`: places the shulker box in front, facing away from
/// the dispenser (or up when the block below is empty).
pub struct ShulkerBoxDispenseBehavior {
    block_item: BlockItem,
}

impl ShulkerBoxDispenseBehavior {
    /// A behavior placing `block`.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self {
            block_item: BlockItem::new(block),
        }
    }
}

impl DefaultDispense for ShulkerBoxDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world = source.world;
        let facing = source.facing();
        let target = source.pos.relative(facing);
        let clicked_face = if world
            .get_block_state(target.below())
            .get_block()
            .config
            .is_air
        {
            facing
        } else {
            Direction::Up
        };
        let context =
            BlockPlaceContext::directional(world, target, facing, &mut stack, clicked_face);
        let success = self.block_item.place(context).consumes_action();
        Dispensed {
            remaining: stack,
            success,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}
