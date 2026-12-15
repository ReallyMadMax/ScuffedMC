//! One table row can retain its roll across enchantments until selected.
//! The preview and the open menu both use the same row seed and cost.
use super::Entity;
use super::{Arc, Player, PowerBook, SECOND, Weak, World, shared::report};
use crate::inventory::menu::kinds::EnchantmentKind;
use steel_registry::blocks::block_state_ext::BlockStateExt;
use steel_registry::{item_stack::ItemStack, items::ItemRef, vanilla_blocks as b};
use steel_utils::BlockPos;

pub(super) struct Pin {
    world: Weak<World>,
    pos: BlockPos,
    kind: ItemRef,
    row: usize,
    seed: i32,
    cost: i32,
}
impl PowerBook {
    pub(crate) fn table_pin(
        &self,
        p: &Player,
        w: &World,
        at: BlockPos,
        item: &ItemStack,
    ) -> Option<(usize, i32, i32)> {
        let pins = self.pins_table.lock();
        let pin = pins.get(&p.uuid())?;
        (std::ptr::eq(pin.world.as_ptr(), w) && pin.pos == at && item.is(pin.kind))
            .then_some((pin.row, pin.seed, pin.cost))
    }
    pub(crate) fn use_pin(
        &self,
        p: &Player,
        w: &World,
        at: BlockPos,
        item: &ItemStack,
        row: usize,
    ) {
        if self
            .table_pin(p, w, at, item)
            .is_some_and(|(index, _, _)| index == row)
        {
            self.pins_table.lock().remove(&p.uuid());
        }
    }
    pub(super) fn pin(
        &self,
        p: &Player,
        w: &Arc<World>,
        at: BlockPos,
        item: &ItemStack,
        row: usize,
        seed: i32,
        shelves: i32,
        reroll: bool,
    ) {
        let current = self
            .table_pin(p, w, at, item)
            .filter(|(idx, _, _)| *idx == row);
        let old = current.map_or(seed, |(_, s, _)| s);
        let new = if reroll { old.wrapping_add(1) } else { old };
        let cost = if !reroll && let Some((_, _, cost)) = current {
            cost
        } else {
            EnchantmentKind::row_cost(new, row, shelves, item)
        };
        self.pins_table.lock().insert(
            p.uuid(),
            Pin {
                world: Arc::downgrade(w),
                pos: at,
                kind: item.item(),
                row,
                seed: new,
                cost,
            },
        );
        report(
            p,
            &format!(
                "{} · offer {}",
                if reroll { "Catalyst" } else { "Pinned" },
                row + 1
            ),
        );
    }
    pub(super) fn light_lamp(&self, p: &Player, w: &Arc<World>, at: BlockPos, now: u64) {
        if !is_lamp(w, at) {
            report(p, "Aim at a redstone lamp or lantern");
            return;
        }
        if p.experience.lock().level() < 1 {
            report(p, "Arc Lamp · one level needed");
            return;
        }
        p.give_experience_levels(-1);
        self.arc_lamps
            .lock()
            .insert(p.uuid(), (Arc::downgrade(w), at, now + 60 * SECOND));
        report(
            p,
            "Arc Lamp · five extra shelves within four blocks for 60 seconds",
        );
    }
    pub(crate) fn extra_shelves(&self, p: &Player, w: &World, at: BlockPos) -> i32 {
        let Some((level, pos, until)) = self.arc_lamps.lock().get(&p.uuid()).cloned() else {
            return 0;
        };
        if std::ptr::eq(level.as_ptr(), w)
            && pos.get_center().distance_squared(at.get_center()) <= 16.
            && p.server().current_tick() < until
            && is_lamp(w, pos)
        {
            5
        } else {
            0
        }
    }
}
fn is_lamp(w: &World, pos: BlockPos) -> bool {
    let block = w.get_block_state(pos).get_block();
    block == &b::REDSTONE_LAMP || block == &b::LANTERN || block == &b::SOUL_LANTERN
}
