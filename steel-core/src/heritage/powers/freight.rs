//! A player links a nearby chest cart, then dispatches it along connected rails.
use super::{
    Cast, ClipBlockShape, ClipFluid, DVec3, Entity, ItemRef, Player, PowerBook, World, WorldAabb,
    push,
    shared::{accessible_chest, report},
};
use crate::{
    behavior::blocks::ChestBlock,
    entity::entities::{ChestMinecartEntity, objects::vehicles::rail_exits},
    inventory::{
        container::Container,
        lock::{ContainerLockGuard, ContainerRef},
    },
};
use std::collections::VecDeque;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _,
    blocks::{block_state_ext::BlockStateExt, properties::BlockStateProperties},
    item_stack::ItemStack,
    vanilla_block_tags::BlockTag,
    vanilla_item_tags::ItemTag,
};
use steel_utils::{BlockPos, BlockStateId, Downcast};

#[derive(Clone, Copy)]
pub(super) struct Link {
    cart: i32,
    tool: ItemRef,
}
pub(super) struct Delivery {
    cart: i32,
    chest: BlockPos,
    rails: VecDeque<BlockPos>,
}

impl PowerBook {
    pub(super) fn finish_delivery(&self, p: &Player, now: u64) {
        let slot = super::TREE_SIZE + 17;
        if let Some(timer) = self.timers.lock().get_mut(&p.uuid()) {
            timer.ready.insert(slot, now + super::SECOND);
        }
        p.send_packet(super::message(&format!("cool {slot} {}", super::SECOND)));
    }

    pub(super) fn link_cart(&self, p: &Player, w: &World) {
        let tool = p.inventory.lock().get_selected_item().item();
        if !REGISTRY.items.is_in_tag(tool, &ItemTag::PICKAXES) {
            report(p, "Hold a pickaxe beside a chest minecart.");
            return;
        }
        let here = p.position();
        let Some(cart) = w
            .get_entities_in_aabb_matching(&WorldAabb::of_size(here, 12., 12., 12.), |e| {
                e.position().distance_squared(here) <= 36.
                    && e.is_alive()
                    && e.downcast_ref::<ChestMinecartEntity>()
                        .is_some_and(|c| !c.chest.has_pending_loot())
            })
            .into_iter()
            .min_by(|a, b| {
                a.position()
                    .distance_squared(here)
                    .total_cmp(&b.position().distance_squared(here))
            })
        else {
            report(p, "Move within six blocks of an opened chest minecart.");
            return;
        };
        if !p.may_interact(w, cart.block_position()) {
            return;
        }
        let mut links = self.carts.lock();
        let same = links
            .get(&p.uuid())
            .is_some_and(|link| link.cart == cart.id() && link.tool == tool);
        if same {
            links.remove(&p.uuid());
        } else {
            links.insert(
                p.uuid(),
                Link {
                    cart: cart.id(),
                    tool,
                },
            );
        }
        drop(links);
        report(
            p,
            if same {
                "Ore Cart disconnected."
            } else {
                "Ore Cart linked. Mine within 64 blocks. Cast again here to unlink."
            },
        );
    }
}
impl Player {
    pub(crate) fn route_ore(
        &self,
        w: &World,
        pos: BlockPos,
        state: BlockStateId,
        tool: &ItemStack,
        mut stack: ItemStack,
        mut receive: impl FnMut(ItemStack),
    ) {
        if state.get_block().has_tag(&BlockTag::C_ORES)
            && let Some(server) = self.server.upgrade()
            && let Some(store) = &server.heritage
            && let Some(product) = store.powers.refine(self, w, pos, &mut stack)
        {
            let left = self.cart_drop(w, state, tool, product);
            if !left.is_empty() {
                receive(left);
            }
        }
        if !stack.is_empty() {
            let left = self.cart_drop(w, state, tool, stack);
            if !left.is_empty() {
                receive(left);
            }
        }
    }
    fn cart_drop(
        &self,
        w: &World,
        state: BlockStateId,
        tool: &ItemStack,
        drop: ItemStack,
    ) -> ItemStack {
        if !state.get_block().has_tag(&BlockTag::C_ORES) {
            return drop;
        }
        let Some(server) = self.server.upgrade() else {
            return drop;
        };
        let Some(store) = &server.heritage else {
            return drop;
        };
        let Some(link) = store.powers.carts.lock().get(&self.uuid()).copied() else {
            return drop;
        };
        if link.tool == tool.item()
            && let Some(entity) = w.get_entity_by_id(link.cart)
            && entity.is_alive()
            && entity.position().distance_squared(self.position()) <= 64. * 64.
            && self.may_interact(w, entity.block_position())
            && let Some(cart) = entity.downcast_ref::<ChestMinecartEntity>()
            && !cart.chest.has_pending_loot()
        {
            return cart.chest.items().lock().add_item(&drop);
        }
        drop
    }
}

fn exits(w: &World, pos: BlockPos) -> Option<[(i32, i32); 2]> {
    if !w.is_loaded(pos) {
        return None;
    }
    let state = w.get_block_state(pos);
    if !state.get_block().has_tag(&BlockTag::RAILS) {
        return None;
    }
    let ((ax, _, az), (bx, _, bz)) = rail_exits(state.get_value(&BlockStateProperties::RAIL_SHAPE));
    Some([(ax, az), (bx, bz)])
}

// A rail has at most two exits. Follow both directions, rejecting gaps, loops
// and adjacent tracks whose rails do not point back to the current track.
fn route(w: &World, start: BlockPos, chest: BlockPos) -> Option<VecDeque<BlockPos>> {
    let mut best = None;
    for mut step in exits(w, start)? {
        let mut at = start;
        let mut path = VecDeque::from([at]);
        for _ in 0..128 {
            if at.get_center().distance_squared(chest.get_center()) <= 1.01 {
                if best
                    .as_ref()
                    .is_none_or(|old: &VecDeque<BlockPos>| path.len() < old.len())
                {
                    best = Some(path);
                }
                break;
            }
            let (dx, dz) = step;
            let Some((next, forward)) = [0, 1, -1].into_iter().find_map(|y| {
                let next = at.offset(dx, y, dz);
                let [a, b] = exits(w, next)?;
                if a == (-dx, -dz) {
                    Some((next, b))
                } else if b == (-dx, -dz) {
                    Some((next, a))
                } else {
                    None
                }
            }) else {
                break;
            };
            if next == start {
                break;
            }
            path.push_back(next);
            at = next;
            step = forward;
        }
    }
    best
}

fn unload(w: &World, cart: &ChestMinecartEntity, pos: BlockPos) -> i32 {
    let Some(target) = ChestBlock::get_container(w.get_block_state(pos), w, pos, false) else {
        return 0;
    };
    let source = ContainerRef::from(cart.chest.items());
    let mut total = 0;
    for dest in &target.containers {
        let Ok(mut locks) = ContainerLockGuard::lock_all(&[&source, dest]) else {
            break;
        };
        let Some([from, to]) = locks.get_disjoint_mut([source.container_id(), dest.container_id()])
        else {
            break;
        };
        total += transfer(from, to);
    }
    total
}

fn transfer(from: &mut dyn Container, to: &mut dyn Container) -> i32 {
    let mut total = 0;
    for i in 0..from.get_container_size() {
        for j in 0..to.get_container_size() {
            let stack = from.get_item(i);
            if stack.is_empty() {
                break;
            }
            let there = to.get_item(j);
            if !to.can_place_item(j, stack)
                || (!there.is_empty() && !ItemStack::is_same_item_same_components(there, stack))
            {
                continue;
            }
            let count = there.count();
            let amount = stack
                .count()
                .min(to.get_max_stack_size_for_item(stack) - count);
            if amount <= 0 {
                continue;
            }
            let mut moved = from.remove_item(i, amount);
            moved.grow(count);
            to.set_item(j, moved);
            total += amount;
        }
    }
    from.set_changed();
    to.set_changed();
    total
}

impl Cast {
    pub(super) fn dispatch(&mut self, p: &Player, w: &World, book: &PowerBook) {
        if self.age == 0 {
            let chest = w
                .clip(
                    self.origin,
                    self.origin + self.aim * 6.,
                    ClipBlockShape::Outline,
                    ClipFluid::None,
                )
                .block_pos;
            if !accessible_chest(p, w, chest) {
                report(p, "Aim at an accessible chest beside the tracks.");
                self.duration = 0;
                return;
            }
            let link = book.carts.lock().get(&p.uuid()).copied();
            let Some(entity) = link.and_then(|link| w.get_entity_by_id(link.cart)) else {
                report(p, "Use Ore Cart to select a chest minecart first.");
                self.duration = 0;
                return;
            };
            let Some(cart) = entity.downcast_ref::<ChestMinecartEntity>() else {
                self.duration = 0;
                return;
            };
            if cart.chest.has_pending_loot() || cart.chest.items().lock().is_empty() {
                report(p, "Load the linked cart before dispatch.");
                self.duration = 0;
                return;
            }
            let Some(rails) = entity
                .as_abstract_minecart()
                .and_then(|c| route(w, c.current_block_pos_or_rail_below(w), chest))
            else {
                report(
                    p,
                    "Connect the cart to a rail beside the chest within 128 tracks.",
                );
                self.duration = 0;
                return;
            };
            self.delivery = Some(Delivery {
                cart: cart.id(),
                chest,
                rails,
            });
            report(
                p,
                "Switchyard dispatched. Stay near the destination while unloading.",
            );
        }
        let Some(job) = &mut self.delivery else {
            return;
        };
        let Some(entity) = w.get_entity_by_id(job.cart) else {
            self.duration = self.age;
            return;
        };
        let Some(cart) = entity.downcast_ref::<ChestMinecartEntity>() else {
            self.duration = self.age;
            return;
        };
        if !cart.is_alive()
            || !p.may_interact(w, cart.block_position())
            || !accessible_chest(p, w, job.chest)
        {
            self.duration = self.age;
            report(p, "Dispatch stopped. Chest or track unavailable.");
            return;
        }
        while let Some(next) = job.rails.front() {
            let delta = (next.get_center() - cart.position()) * DVec3::new(1., 0., 1.);
            if delta.length_squared() > 0.12 {
                if delta.length_squared() > 3. || exits(w, *next).is_none() {
                    self.duration = self.age;
                    return;
                }
                push(cart, delta.normalize_or_zero() * 0.28);
                return;
            }
            job.rails.pop_front();
        }
        push(cart, DVec3::ZERO);
        if cart.position().distance_squared(job.chest.get_center()) < 4. {
            let count = unload(w, cart, job.chest);
            report(
                p,
                &format!("Switchyard · {count} delivered. Overflow stays in the cart."),
            );
        }
        self.duration = self.age;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::container::SimpleContainer;
    use steel_registry::vanilla_items;

    #[test]
    fn switchyard_retains_excess_and_never_replaces_unrelated_stacks() {
        let diamonds = |count| ItemStack::with_count(&vanilla_items::DIAMOND, count);
        let mut cart = SimpleContainer::from_items(vec![diamonds(5)]);
        let mut chest =
            SimpleContainer::from_items(vec![ItemStack::new(&vanilla_items::STONE), diamonds(62)]);
        assert_eq!(transfer(&mut cart, &mut chest), 2);
        assert_eq!(cart.get_item(0).count(), 3);
        assert_eq!(chest.get_item(1).count(), 64);
        assert!(chest.get_item(0).is(&vanilla_items::STONE));
        assert_eq!(transfer(&mut cart, &mut chest), 0);
        assert_eq!(cart.get_item(0).count(), 3);
        let mut empty = SimpleContainer::new(1);
        assert_eq!(transfer(&mut cart, &mut empty), 3);
        assert!(cart.is_empty());
        assert_eq!(empty.get_item(0).count(), 3);
    }
}
