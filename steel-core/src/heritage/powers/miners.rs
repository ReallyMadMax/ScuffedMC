//! Inventory-backed mining actions. No world edits outside the loaded, permitted area.
use super::shared::report;
use super::{Arc, Cast, ClipBlockShape, ClipFluid, Entity, Player, PowerBook, World};
use crate::inventory::container::Container;
use steel_registry::{
    blocks::{BlockRef, block_state_ext::BlockStateExt},
    items::ItemRef,
    vanilla_block_tags::BlockTag,
    vanilla_blocks as b, vanilla_items as items,
};
use steel_utils::{BlockPos, Direction, types::UpdateFlags};

pub(super) const fn seconds(id: u8) -> Option<u64> {
    match id {
        3 | 5 | 10 | 27 => Some(1),
        11 | 20 => Some(60),
        17 => Some(30),
        _ => None,
    }
}
pub(super) fn place(
    p: &Player,
    w: &Arc<World>,
    pos: BlockPos,
    block: BlockRef,
    item: ItemRef,
) -> bool {
    material(p, w, pos, block, item, false)
}

fn material(
    p: &Player,
    w: &Arc<World>,
    pos: BlockPos,
    block: BlockRef,
    item: ItemRef,
    track: bool,
) -> bool {
    if !w.is_loaded(pos) || !p.get_abilities().may_build || !p.may_interact(w, pos) {
        return false;
    }
    let current = w.get_block_state(pos);
    if block == &b::COBBLESTONE {
        if (track && !current.is_air()) || (!track && current.get_block() != &b::LAVA) {
            return false;
        }
    } else if !current.is_air()
        || !w
            .get_block_state(pos.below())
            .is_face_sturdy_at(pos.below(), Direction::Up)
    {
        return false;
    }
    let mut inv = p.inventory.lock();
    let Some(slot) = (0..if track { 36 } else { 9 }).find(|&slot| inv.get_item(slot).is(item))
    else {
        return false;
    };
    let taken = inv.remove_item(slot, 1);
    drop(inv);
    if taken.is_empty() {
        return false;
    }
    if w.set_block_if_unchanged(pos, current, block.default_state(), UpdateFlags::UPDATE_ALL)
        == crate::world::ConditionalBlockSetResult::Changed
    {
        return true;
    }
    let rest = p.inventory.lock().add_or_return(taken);
    if !rest.is_empty() {
        w.pop_resource(p.block_position(), rest);
    }
    false
}
impl Cast {
    pub(super) fn miner(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let here = p.block_position();
        if self.id == 17 {
            self.dispatch(p, w, book);
            return;
        }
        if self.age != 0 {
            return;
        }
        let pos = w
            .clip(
                self.origin,
                self.origin + self.aim * 6.,
                ClipBlockShape::Outline,
                ClipFluid::Any,
            )
            .block_pos;
        match self.id {
            3 => {
                if !place(p, w, here, &b::TORCH, &items::TORCH) {
                    report(p, "Carry a hotbar torch and stand on solid ground.");
                }
            }

            10 => silk_pocket(p, w, pos),
            27 => book.link_cart(p, w),
            _ => {}
        }
    }
}

fn silk_pocket(p: &Player, w: &Arc<World>, pos: BlockPos) {
    use steel_registry::{
        ItemStackTemplate,
        data_components::{components::ItemContainerContents, vanilla_components::CONTAINER},
    };
    if !super::shared::ready_to_mine(p) {
        return;
    }
    let mut inv = p.inventory.lock();
    let mut pick = inv.get_selected_item().clone();
    if pick.has(CONTAINER) {
        let contents = pick.get_or_default(CONTAINER, ItemContainerContents::empty());
        let [Some(block)] = contents.items() else {
            return;
        };
        if !inv.get_offhand_item().is_empty() {
            drop(inv);
            report(p, "Silk Pocket · empty your offhand to withdraw");
            return;
        }
        pick.remove(CONTAINER);
        inv.set_selected_item(pick);
        inv.set_offhand_item(block.create());
        drop(inv);
        report(p, "Silk Pocket · block moved to offhand");
        return;
    }
    drop(inv);
    if !w.is_loaded(pos)
        || !p.may_interact(w, pos)
        || !p.get_abilities().may_build
        || !p.is_within_block_interaction_range(pos)
        || p.has_infinite_materials()
    {
        report(p, "Silk Pocket · mine within reach in Survival");
        return;
    }
    let state = w.get_block_state(pos);
    if ![
        BlockTag::C_ORES,
        BlockTag::BASE_STONE_OVERWORLD,
        BlockTag::BASE_STONE_NETHER,
    ]
    .iter()
    .any(|tag| state.get_block().has_tag(tag))
        || !pick.is_correct_tool_for_drops(state)
        || w.get_block_entity(pos).is_some()
    {
        report(
            p,
            "Silk Pocket · aim at stone or ore with a suitable pickaxe",
        );
        return;
    }
    p.block_breaking.lock().break_for_harvest(
        p,
        w,
        pos,
        crate::player::game_mode::block_breaking::Harvest::SilkPocket,
        |item| {
            let mut inv = p.inventory.lock();
            let tool = inv.get_selected_item();
            if !tool.is_empty()
                && tool.item() == pick.item()
                && !tool.has(CONTAINER)
                && !item.has(CONTAINER)
                && item.count() == 1
                && let Ok(template) = ItemStackTemplate::from_stack(&item)
                && let Ok(contents) = ItemContainerContents::new(vec![Some(template)])
            {
                inv.with_selected_item_mut(|tool| tool.set(CONTAINER, contents));
                drop(inv);
                report(
                    p,
                    "Silk Pocket · block stored in pick. Cast again to withdraw",
                );
            } else {
                drop(inv);
                w.pop_resource(pos, item);
            }
        },
    );
}

/// Reserve no materials until we know the gap has a landing in the loaded tunnel.
pub(super) fn roadbed(
    p: &Player,
    w: &Arc<World>,
    base: BlockPos,
    dx: i32,
    dz: i32,
    step: i32,
) -> bool {
    let floor = base.below();
    let mut gap = 0;
    loop {
        let at = floor.offset(dx * gap, 0, dz * gap);
        if !w.is_loaded(at) || !p.may_interact(w, at) {
            report(p, "Railwright · inaccessible floor");
            return false;
        }
        let state = w.get_block_state(at);
        if state.is_face_sturdy_at(at, Direction::Up) {
            break;
        }
        if !state.is_air() || gap >= 3 || step + gap >= 60 {
            report(p, "Railwright · no safe landing within three blocks");
            return false;
        }
        gap += 1;
    }
    let inv = p.inventory.lock();
    let count = |item: ItemRef| {
        (0..36)
            .map(|slot| inv.get_item(slot))
            .filter(|s| s.is(item))
            .map(|s| s.count())
            .sum::<i32>()
    };
    if count(&items::RAIL) < gap + 1 || count(&items::COBBLESTONE) < gap {
        drop(inv);
        report(
            p,
            "Railwright · need rails and cobblestone to reach solid ground",
        );
        return false;
    }
    drop(inv);
    gap == 0 || material(p, w, floor, &b::COBBLESTONE, &items::COBBLESTONE, true)
}

pub(super) fn track(
    p: &Player,
    w: &Arc<World>,
    base: BlockPos,
    dx: i32,
    dz: i32,
    light: bool,
) -> bool {
    if !material(p, w, base, &b::RAIL, &items::RAIL, true) {
        report(p, "Railwright · track obstructed");
        return false;
    }
    if light
        && ![1, -1].into_iter().any(|sign| {
            material(
                p,
                w,
                base.offset(sign * dz, 0, sign * dx),
                &b::TORCH,
                &items::TORCH,
                true,
            )
        })
    {
        report(p, "Railwright · no torch or solid shoulder");
    }
    super::workshop::signal(w, "rail", base, base);
    true
}

#[cfg(test)]
mod tests {
    use super::super::Mining;
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{
        ItemStackTemplate, data_components::vanilla_components::CONTAINER, init_vanilla_registry,
        item_stack::ItemStack,
    };
    use steel_utils::ChunkPos;

    #[test]
    fn pocket_travels_with_pick_and_never_replaces_offhand() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_pocket");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Silk", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let at = BlockPos::new(8, 65, 8);
        p.teleport_to(at.get_center() + glam::DVec3::Z * 3. - glam::DVec3::Y)
            .unwrap();
        w.set_block(at, b::DIAMOND_ORE.default_state(), UpdateFlags::UPDATE_ALL);
        p.set_crouching(true);
        p.inventory
            .lock()
            .set_selected_item(ItemStack::new(&items::DIAMOND_PICKAXE));
        silk_pocket(&p, w, at);
        assert!(w.get_block_state(at).is_air());
        {
            let mut inv = p.inventory.lock();
            let pick = ItemStackTemplate::from_stack(inv.get_selected_item())
                .unwrap()
                .create();
            assert!(pick.has(CONTAINER));
            inv.set_selected_item(pick);
            inv.set_offhand_item(ItemStack::new(&items::TORCH));
        }
        silk_pocket(&p, w, at);
        assert!(p.inventory.lock().get_offhand_item().is(&items::TORCH));
        p.inventory.lock().set_offhand_item(ItemStack::empty());
        silk_pocket(&p, w, at);
        let inv = p.inventory.lock();
        assert!(!inv.get_selected_item().has(CONTAINER));
        assert!(inv.get_offhand_item().is(&items::DIAMOND_ORE));
    }
    #[test]
    fn railwright_spans_three_blocks_from_inventory_and_stops_at_ore() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_railwright");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Builder", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let start = BlockPos::new(3, 65, 8);
        p.teleport_to(start.get_center()).unwrap();
        p.set_crouching(true);
        {
            let mut inv = p.inventory.lock();
            inv.set_selected_item(ItemStack::new(&items::DIAMOND_PICKAXE));
            for (slot, item, count) in [
                (9, &items::RAIL, 10),
                (10, &items::TORCH, 4),
                (11, &items::COBBLESTONE, 3),
            ] {
                inv.set_item(slot, ItemStack::with_count(item, count));
            }
        }
        let mut cast = Cast::new(&p, w, Mining, 18, 240);
        cast.origin = start.above().get_center();
        cast.aim = glam::DVec3::X;
        let book = PowerBook::default();
        let first = start.east();
        assert!(!roadbed(&p, w, first, 1, 0, 1));
        assert_eq!(p.inventory.lock().get_item(11).count(), 3);
        for x in [1, 5, 6] {
            for z in -1..=1 {
                w.set_block(
                    start.offset(x, -1, z),
                    b::STONE.default_state(),
                    UpdateFlags::UPDATE_NONE,
                );
            }
            w.set_block(
                start.offset(x, 0, 0),
                b::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            );
        }
        w.set_block(
            start.offset(6, 2, 1),
            b::IRON_ORE.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        for step in 0..6 {
            cast.age = step * 4;
            cast.shared(&p, w, &book, cast.age);
        }
        for x in 1..=5 {
            assert_eq!(
                w.get_block_state(start.offset(x, 0, 0)).get_block(),
                &b::RAIL
            );
        }
        assert_eq!(w.get_block_state(first.south()).get_block(), &b::TORCH);
        assert_eq!(
            w.get_block_state(start.offset(6, 0, 0)).get_block(),
            &b::STONE
        );
        assert_eq!(cast.duration, 20);
        assert_eq!(p.inventory.lock().get_item(9).count(), 5);
        assert_eq!(p.inventory.lock().get_item(10).count(), 3);
    }
}
