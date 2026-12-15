//! Session links and fuel accounting for drops produced by the normal break path.
use super::{
    Arc, Cast, Entity, Player, PowerBook, SyncMutex, Weak, World, allies, message, shared::report,
};
use crate::{
    block_entity::BlockEntity,
    inventory::{container::Container, lock::ContainerLockGuard},
    world::ConditionalBlockSetResult,
};
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, item_stack::ItemStack, vanilla_blocks as b,
    vanilla_items as items,
};
use steel_utils::{BlockPos, types::UpdateFlags};

#[derive(Default)]
pub(super) struct Workshop {
    furnace: Option<Weak<dyn BlockEntity>>,
    plug: Weak<SyncMutex<f32>>,
    fuel: Weak<SyncMutex<f32>>,
    world: Weak<World>,
}
pub(super) fn signal(w: &World, kind: &str, at: BlockPos, to: BlockPos) {
    let msg = format!(
        "work {kind} {} {} {} {} {} {}",
        at.x(),
        at.y(),
        at.z(),
        to.x(),
        to.y(),
        to.z()
    );
    for viewer in allies(w, at.get_center(), 48.) {
        viewer.send_packet(message(&msg));
    }
}
impl Cast {
    pub(super) fn prepare_workshop(
        &self,
        p: &Player,
        w: &Arc<World>,
        book: &PowerBook,
        at: BlockPos,
        miss: bool,
    ) -> bool {
        let furnace = if self.id == 5 {
            if miss
                || !p.is_within_block_interaction_range(at)
                || !w.is_loaded(at)
                || !p.may_interact(w, at)
                || ![&b::FURNACE, &b::BLAST_FURNACE, &b::SMOKER]
                    .contains(&w.get_block_state(at).get_block())
            {
                report(p, "Coal Chute · aim at a nearby furnace");
                return false;
            }
            let Some(be) = w
                .get_block_entity(at)
                .filter(|be| be.container_ref().is_some_and(|c| c.still_valid(p)))
            else {
                report(p, "Coal Chute · furnace unavailable");
                return false;
            };
            Some(Arc::downgrade(&be))
        } else {
            None
        };
        let mut workshops = book.workshops.lock();
        let ws = workshops.entry(p.uuid()).or_default();
        if !ws.in_world(w) {
            *ws = Workshop {
                world: Arc::downgrade(w),
                ..Workshop::default()
            };
        }
        let text = match self.id {
            5 => {
                let same = ws
                    .furnace
                    .as_ref()
                    .zip(furnace.as_ref())
                    .is_some_and(|(a, b)| a.ptr_eq(b));
                if same {
                    ws.furnace = None;
                    "Coal Chute · disconnected"
                } else {
                    ws.furnace = furnace;
                    "Coal Chute · linked within 64 blocks"
                }
            }
            11 => {
                ws.plug = Arc::downgrade(&self.power);
                "Lava Plug · carry cobblestone and mine for 60s"
            }
            20 => {
                ws.fuel = Arc::downgrade(&self.power);
                "Smelter · one coal per eight raw drops for 60s"
            }
            _ => return false,
        };
        drop(workshops);
        report(p, text);
        true
    }
}
impl Workshop {
    fn in_world(&self, w: &World) -> bool {
        std::ptr::eq(self.world.as_ptr(), w)
    }
}

fn deposit(be: &dyn BlockEntity, stack: &mut ItemStack) -> i32 {
    let Some(dest) = be.container_ref() else {
        return 0;
    };
    let Ok(mut guard) = ContainerLockGuard::lock_all(&[&dest]) else {
        return 0;
    };
    let key = dest.container_id();
    let Some(furnace) = guard.get(key) else {
        return 0;
    };
    let current = furnace.get_item(1);
    if !current.is_empty() && !ItemStack::is_same_item_same_components(current, stack) {
        return 0;
    }
    let count = stack.count().min(stack.max_stack_size() - current.count());
    if count <= 0 {
        return 0;
    }
    let updated = stack.copy_with_count(current.count() + count);
    if !guard.set_item(key, 1, updated) {
        return 0;
    }
    stack.shrink(count);
    count
}
fn smelt(p: &Player, credit: &SyncMutex<f32>, stack: &mut ItemStack) -> Option<ItemStack> {
    let (_, product) = [
        (&items::RAW_IRON, &items::IRON_INGOT),
        (&items::RAW_GOLD, &items::GOLD_INGOT),
        (&items::RAW_COPPER, &items::COPPER_INGOT),
    ]
    .into_iter()
    .find(|(raw, _)| stack.is(raw))?;
    let mut heat = credit.lock();
    let mut inv = p.inventory.lock();
    let mut count = 0;
    while count < stack.count() {
        if *heat < 1. {
            let Some(slot) = (0..36).find(|&i| inv.get_item(i).is(&items::COAL)) else {
                break;
            };
            if inv.remove_item(slot, 1).is_empty() {
                break;
            }
            *heat += 8.;
        }
        *heat -= 1.;
        count += 1;
    }
    drop(inv);
    let left = *heat as i32;
    drop(heat);
    if count == 0 {
        report(p, "Smelter · no coal, keeping raw ore");
        return None;
    }
    stack.shrink(count);
    report(p, &format!("Smelter · {count} smelted · {left} heat left"));
    Some(ItemStack::with_count(product, count))
}

impl PowerBook {
    pub(super) fn refine(
        &self,
        p: &Player,
        w: &World,
        pos: BlockPos,
        stack: &mut ItemStack,
    ) -> Option<ItemStack> {
        let (be, credit) = {
            let all = self.workshops.lock();
            let ws = all.get(&p.uuid()).filter(|ws| ws.in_world(w))?;
            (
                ws.furnace.as_ref().and_then(Weak::upgrade),
                ws.fuel.upgrade(),
            )
        };
        if stack.is(&items::COAL) {
            let be = be?;
            let at = be.get_block_pos();
            if at.get_center().distance_squared(p.position()) > 64. * 64.
                || !w.is_loaded(at)
                || !p.may_interact(w, at)
                || !w
                    .get_block_entity(at)
                    .is_some_and(|live| Arc::ptr_eq(&live, &be))
            {
                report(p, "Coal Chute · furnace unavailable, coal kept");
                return None;
            }
            let count = deposit(be.as_ref(), stack);
            if count > 0 {
                signal(w, "coal", pos, at);
            }
            report(
                p,
                &format!("Coal Chute · {count} delivered · {} left", stack.count()),
            );
            return None;
        }
        let ingots = smelt(p, credit?.as_ref(), stack)?;
        signal(w, "smelt", pos, pos);
        Some(ingots)
    }

    pub(crate) fn seal_breach(&self, p: &Player, w: &Arc<World>, pos: BlockPos) {
        if !self
            .workshops
            .lock()
            .get(&p.uuid())
            .is_some_and(|ws| ws.in_world(w) && ws.plug.strong_count() > 0)
            || !p.get_abilities().may_build
            || p.has_infinite_materials()
            || !w.get_block_state(pos).is_air()
        {
            return;
        }
        for at in [
            pos.above(),
            pos.north(),
            pos.south(),
            pos.east(),
            pos.west(),
            pos.below(),
        ] {
            if !w.is_loaded(at) || !p.may_interact(w, at) {
                continue;
            }
            let state = w.get_block_state(at);
            if state.get_block() != &b::LAVA {
                continue;
            }
            let stone = {
                let mut inv = p.inventory.lock();
                let Some(slot) = (0..36).find(|&i| inv.get_item(i).is(&items::COBBLESTONE)) else {
                    report(p, "Lava Plug · out of cobblestone");
                    return;
                };
                inv.remove_item(slot, 1)
            };
            if stone.is_empty() {
                return;
            }
            if w.set_block_if_unchanged(
                at,
                state,
                b::COBBLESTONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ) == ConditionalBlockSetResult::Changed
            {
                signal(w, "plug", pos, at);
                report(p, "Lava Plug · sealed breach");
            } else {
                let rest = p.inventory.lock().add_or_return(stone);
                if !rest.is_empty() {
                    w.pop_resource(p.block_position(), rest);
                }
            }
        }
    }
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
    use steel_registry::init_vanilla_registry;
    use steel_utils::ChunkPos;

    #[test]
    fn mining_uses_real_fuel_capacity_and_expires_with_cast() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_workshop");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Forge", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let at = BlockPos::new(8, 65, 8);
        p.teleport_to(at.get_center() + glam::DVec3::Z * 3. - glam::DVec3::Y)
            .unwrap();
        let book = PowerBook::default();
        let link = Cast::new(&p, w, Mining, 5, 20);
        assert!(!link.prepare_workshop(&p, w, &book, at, false));
        w.set_block(at, b::FURNACE.default_state(), UpdateFlags::UPDATE_ALL);
        assert!(link.prepare_workshop(&p, w, &book, at, false));
        let mined = at.east();
        let mut coal = ItemStack::with_count(&items::COAL, 63);
        book.refine(&p, w, mined, &mut coal);
        assert!(coal.is_empty());
        let mut coal = ItemStack::with_count(&items::COAL, 3);
        book.refine(&p, w, mined, &mut coal);
        assert_eq!(coal.count(), 2);
        w.set_block(at, b::AIR.default_state(), UpdateFlags::UPDATE_ALL);
        w.set_block(at, b::FURNACE.default_state(), UpdateFlags::UPDATE_ALL);
        book.refine(&p, w, mined, &mut coal);
        assert_eq!(coal.count(), 2);

        let heat = Cast::new(&p, w, Mining, 20, 1200);
        assert!(heat.prepare_workshop(&p, w, &book, at, true));
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::COAL, 1));
        let mut raw = ItemStack::with_count(&items::RAW_COPPER, 5);
        let product = book.refine(&p, w, mined, &mut raw).unwrap();
        assert!(product.is(&items::COPPER_INGOT) && product.count() == 5 && raw.is_empty());
        let mut raw = ItemStack::with_count(&items::RAW_IRON, 4);
        let product = book.refine(&p, w, mined, &mut raw).unwrap();
        assert!(product.is(&items::IRON_INGOT) && product.count() == 3 && raw.count() == 1);
        drop(heat);
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::COAL, 1));
        assert!(book.refine(&p, w, mined, &mut raw).is_none());
        assert_eq!(raw.count(), 1);

        let plug = Cast::new(&p, w, Mining, 11, 1200);
        assert!(plug.prepare_workshop(&p, w, &book, at, true));
        w.set_block(
            mined.east(),
            b::LAVA.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        book.seal_breach(&p, w, mined);
        assert_eq!(w.get_block_state(mined.east()).get_block(), &b::LAVA);
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::COBBLESTONE, 2));
        book.seal_breach(&p, w, mined);
        assert_eq!(w.get_block_state(mined.east()).get_block(), &b::COBBLESTONE);
        assert_eq!(p.inventory.lock().get_selected_item().count(), 1);
        drop(plug);
        w.set_block(
            mined.east(),
            b::LAVA.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        book.seal_breach(&p, w, mined);
        assert_eq!(w.get_block_state(mined.east()).get_block(), &b::LAVA);
    }
}
