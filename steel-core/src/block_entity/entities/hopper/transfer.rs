//! Vanilla `HopperBlockEntity` item transfer: pushing, pulling and item pickup.
//!
//! Each vanilla `Container` touched by a transfer is resolved to a
//! [`FoundContainer`] (one storage, or two for a double chest) and locked
//! together with the hopper through one [`ContainerLockGuard`]. Container
//! notifications follow vanilla's boundaries: a hopper's own `setItem` and
//! `removeItem` do not call `setChanged`, while other block-entity containers'
//! do, so those go through the guard's notifying methods.
//!
//! Not yet covered, because Steel lacks the vanilla foundations:
//! - Entity containers (chest/hopper minecarts, chest boats) found by
//!   `getEntityContainer`. No Steel entity is a container yet, so vanilla's
//!   random pick among them (and its `level.random` draw) never happens.
//! - `WorldlyContainerHolder` blocks (the composter).

use std::sync::Arc;

use glam::DVec3;
use smallvec::{SmallVec, smallvec};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, Direction, EnumProperty,
};
use steel_registry::blocks::shapes::is_shape_full_block;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, WorldAabb};

use super::{HopperBlockEntity, MOVE_ITEM_SPEED};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::ChestBlock;
use crate::block_entity::{BlockEntity as _, SharedBlockEntity, entities::ChestBlockEntity};
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, RemovalReason, SharedEntity};
use crate::inventory::container::Container;
use crate::inventory::lock::{ContainerId, ContainerLockGuard, ContainerRef};
use crate::world::{LevelReader as _, World};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::FACING_HOPPER;
const ENABLED: &BoolProperty = &BlockStateProperties::ENABLED;

/// Vanilla `Hopper.SUCK_AABB` (`Block.column(16, 11, 32)`), relative to the hopper's block origin.
fn suck_aabb() -> WorldAabb {
    const SUCK_MIN_Y: f64 = 11.0 / 16.0;
    const SUCK_MAX_Y: f64 = 2.0;
    WorldAabb::from_min_max(
        DVec3::new(0.0, SUCK_MIN_Y, 0.0),
        DVec3::new(1.0, SUCK_MAX_Y, 1.0),
    )
}

/// What a hopper tries after pushing: vanilla's `tryMoveItems` action supplier.
pub(super) enum PullSource<'a> {
    /// `suckInItems`: pull from the container or item entities above.
    Above,
    /// `addItem(hopper, itemEntity)`: absorb one item entity that entered the hopper.
    Entity(&'a ItemEntity),
}

/// The hopper side of a transfer, used for vanilla's chained-hopper cooldown rule.
#[derive(Clone)]
enum HopperHandle<'a> {
    Borrowed(&'a HopperBlockEntity),
    Shared(SharedBlockEntity),
}

impl HopperHandle<'_> {
    fn get(&self) -> &HopperBlockEntity {
        match self {
            Self::Borrowed(hopper) => hopper,
            Self::Shared(entity) => entity
                .downcast_ref::<HopperBlockEntity>()
                .expect("shared hopper handles are only built from hopper block entities"),
        }
    }
}

/// A vanilla `Container` found in the world, as `getContainerAt` returns it.
struct FoundContainer<'a> {
    /// Backing storages in vanilla slot order (the right half first for double chests).
    parts: SmallVec<[ContainerRef; 2]>,
    /// Set when the container is a hopper block entity.
    hopper: Option<HopperHandle<'a>>,
}

impl<'a> FoundContainer<'a> {
    fn of_hopper(hopper: &'a HopperBlockEntity) -> Self {
        Self {
            parts: smallvec![hopper.hopper_container().clone()],
            hopper: Some(HopperHandle::Borrowed(hopper)),
        }
    }

    fn as_hopper(&self) -> Option<&HopperBlockEntity> {
        self.hopper.as_ref().map(HopperHandle::get)
    }

    fn part_ids(&self) -> impl Iterator<Item = ContainerId> + '_ {
        self.parts.iter().map(ContainerRef::container_id)
    }

    /// Maps a vanilla slot index onto the storage that holds it (vanilla `CompoundContainer`).
    fn locate(&self, guard: &ContainerLockGuard, slot: usize) -> (ContainerId, usize) {
        let mut local = slot;
        for id in self.part_ids() {
            let size = part(guard, id).get_container_size();
            if local < size {
                return (id, local);
            }
            local -= size;
        }
        panic!("slot {slot} is outside the found container");
    }

    fn size(&self, guard: &ContainerLockGuard) -> usize {
        self.part_ids()
            .map(|id| part(guard, id).get_container_size())
            .sum()
    }

    fn is_empty(&self, guard: &ContainerLockGuard) -> bool {
        self.part_ids().all(|id| part(guard, id).is_empty())
    }

    fn get_item<'g>(&self, guard: &'g ContainerLockGuard, slot: usize) -> &'g ItemStack {
        let (id, local) = self.locate(guard, slot);
        part(guard, id).get_item(local)
    }

    fn get_item_mut<'g>(
        &self,
        guard: &'g mut ContainerLockGuard,
        slot: usize,
    ) -> &'g mut ItemStack {
        let (id, local) = self.locate(guard, slot);
        part_mut(guard, id).get_item_mut(local)
    }

    /// Vanilla `WorldlyContainer.getSlotsForFace`; `None` for plain containers.
    ///
    /// Compound containers are never worldly in vanilla.
    fn slots_for_face(
        &self,
        guard: &ContainerLockGuard,
        direction: Direction,
    ) -> Option<&'static [usize]> {
        match self.parts.as_slice() {
            [single] => part(guard, single.container_id()).slots_for_face(direction),
            _ => None,
        }
    }

    /// Vanilla `getSlots`: the worldly face view, else every slot in order.
    fn slots(&self, guard: &ContainerLockGuard, direction: Direction) -> SmallVec<[usize; 54]> {
        self.slots_for_face(guard, direction).map_or_else(
            || (0..self.size(guard)).collect(),
            |slots| slots.iter().copied().collect(),
        )
    }

    /// The container's own `setItem`, with vanilla's per-type notification.
    fn set_item(&self, guard: &mut ContainerLockGuard, slot: usize, stack: ItemStack) {
        let (id, local) = self.locate(guard, slot);
        if self.hopper.is_some() {
            // Vanilla `HopperBlockEntity.setItem` limits the stack but does not call `setChanged`.
            let container = part_mut(guard, id);
            let limit = container.get_max_stack_size_for_item(&stack);
            let mut stack = stack;
            if stack.count() > limit {
                stack.set_count(limit);
            }
            container.set_item(local, stack);
        } else {
            guard.set_item(id, local, stack);
        }
    }

    /// The container's own `removeItem`, with vanilla's per-type notification.
    fn remove_item(&self, guard: &mut ContainerLockGuard, slot: usize, count: i32) -> ItemStack {
        let (id, local) = self.locate(guard, slot);
        if self.hopper.is_some() {
            // Vanilla `HopperBlockEntity.removeItem` does not call `setChanged`.
            part_mut(guard, id).remove_item(local, count)
        } else {
            guard
                .remove_item(id, local, count)
                .unwrap_or_else(ItemStack::empty)
        }
    }

    /// Vanilla `Container.setChanged`; a compound container notifies both halves.
    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        for id in self.part_ids().collect::<SmallVec<[_; 2]>>() {
            guard.set_changed(id);
        }
    }
}

fn part(guard: &ContainerLockGuard, id: ContainerId) -> &dyn Container {
    guard
        .get(id)
        .expect("every found container part is locked by the transfer guard")
}

fn part_mut(guard: &mut ContainerLockGuard, id: ContainerId) -> &mut dyn Container {
    guard
        .get_mut(id)
        .expect("every found container part is locked by the transfer guard")
}

/// Locks the hopper's own storage together with `other`'s storages.
fn lock_with(
    hopper: &FoundContainer<'_>,
    other: &FoundContainer<'_>,
) -> Option<ContainerLockGuard> {
    let refs: SmallVec<[&ContainerRef; 3]> =
        hopper.parts.iter().chain(other.parts.iter()).collect();
    ContainerLockGuard::lock_all(&refs).ok()
}

/// Vanilla `tryMoveItems`: push, then pull, then start the cooldown if anything moved.
pub(super) fn try_move_items(
    world: &Arc<World>,
    pos: BlockPos,
    state: BlockStateId,
    hopper: &HopperBlockEntity,
    pull: PullSource<'_>,
) -> bool {
    if hopper.is_on_cooldown() || !state.get_value(ENABLED) {
        return false;
    }
    let own = FoundContainer::of_hopper(hopper);
    let Ok(guard) = ContainerLockGuard::lock_all(&[own.parts[0].clone()]) else {
        return false;
    };
    let is_empty = own.is_empty(&guard);
    let inventory_full = (0..own.size(&guard)).all(|slot| {
        let stack = own.get_item(&guard, slot);
        !stack.is_empty() && stack.count() == stack.max_stack_size()
    });
    drop(guard);

    let mut changed = false;
    if !is_empty {
        changed = eject_items(world, pos, state, &own);
    }
    if !inventory_full {
        changed |= match pull {
            PullSource::Above => suck_in_items(world, pos, &own),
            PullSource::Entity(item) => add_item_entity(&own, item),
        };
    }
    if changed {
        hopper.set_cooldown(MOVE_ITEM_SPEED);
        // Vanilla static `BlockEntity.setChanged(level, pos, state)`.
        hopper.set_changed();
        return true;
    }
    false
}

/// Vanilla `ejectItems`: move one item into the container the hopper faces.
fn eject_items(
    world: &Arc<World>,
    pos: BlockPos,
    state: BlockStateId,
    own: &FoundContainer<'_>,
) -> bool {
    let facing = state.get_value(FACING);
    let Some(target) = container_at(world, pos.relative(facing)) else {
        return false;
    };
    let direction = facing.opposite();
    let Some(mut guard) = lock_with(own, &target) else {
        return false;
    };
    if is_full_container(&guard, &target, direction) {
        return false;
    }
    for slot in 0..own.size(&guard) {
        let original = own.get_item(&guard, slot).clone();
        if original.is_empty() {
            continue;
        }
        let moving = own.remove_item(&mut guard, slot, 1);
        let rest = add_item(&mut guard, Some(own), &target, moving, Some(direction));
        if rest.is_empty() {
            target.set_changed(&mut guard);
            return true;
        }
        restore_slot(&mut guard, own, slot, original);
    }
    false
}

/// Vanilla's failed-move rollback: `itemStack.setCount(originalCount)`, then
/// `setItem` again when the slot had been emptied.
fn restore_slot(
    guard: &mut ContainerLockGuard,
    container: &FoundContainer<'_>,
    slot: usize,
    original: ItemStack,
) {
    if original.count() == 1 {
        container.set_item(guard, slot, original);
    } else {
        container
            .get_item_mut(guard, slot)
            .set_count(original.count());
    }
}

/// Vanilla `isFullContainer`.
fn is_full_container(
    guard: &ContainerLockGuard,
    container: &FoundContainer<'_>,
    direction: Direction,
) -> bool {
    container.slots(guard, direction).into_iter().all(|slot| {
        let stack = container.get_item(guard, slot);
        stack.count() >= stack.max_stack_size()
    })
}

/// Vanilla `suckInItems`: pull one item from the container above, or absorb item entities.
fn suck_in_items(world: &Arc<World>, pos: BlockPos, own: &FoundContainer<'_>) -> bool {
    let above = pos.above();
    if let Some(source) = container_at(world, above) {
        let Some(mut guard) = lock_with(own, &source) else {
            return false;
        };
        for slot in source.slots(&guard, Direction::Down) {
            if try_take_in_item_from_slot(&mut guard, own, &source, slot, Direction::Down) {
                return true;
            }
        }
        return false;
    }

    let above_state = world.get_block_state(above);
    let is_blocked = is_shape_full_block(above_state.get_static_collision_shape())
        && !above_state
            .get_block()
            .has_tag(&BlockTag::DOES_NOT_BLOCK_HOPPERS);
    if is_blocked {
        return false;
    }
    items_at_and_above(world, pos).iter().any(|entity| {
        entity
            .downcast_ref::<ItemEntity>()
            .is_some_and(|item| add_item_entity(own, item))
    })
}

/// Vanilla `tryTakeInItemFromSlot`.
fn try_take_in_item_from_slot(
    guard: &mut ContainerLockGuard,
    own: &FoundContainer<'_>,
    source: &FoundContainer<'_>,
    slot: usize,
    direction: Direction,
) -> bool {
    let original = source.get_item(guard, slot).clone();
    if original.is_empty()
        || !can_take_item_from_container(guard, own, source, &original, slot, direction)
    {
        return false;
    }
    let moving = source.remove_item(guard, slot, 1);
    let rest = add_item(guard, Some(source), own, moving, None);
    if rest.is_empty() {
        source.set_changed(guard);
        return true;
    }
    restore_slot(guard, source, slot, original);
    false
}

/// Vanilla `canTakeItemFromContainer`.
fn can_take_item_from_container(
    guard: &ContainerLockGuard,
    into: &FoundContainer<'_>,
    from: &FoundContainer<'_>,
    stack: &ItemStack,
    slot: usize,
    direction: Direction,
) -> bool {
    let (from_id, local) = from.locate(guard, slot);
    let destination = part(guard, into.parts[0].container_id());
    let source = part(guard, from_id);
    source.can_take_item(destination, local, stack)
        && (from.slots_for_face(guard, direction).is_none()
            || source.can_take_item_through_face(local, stack, direction))
}

/// Vanilla `addItem(Container, ItemEntity)`.
fn add_item_entity(own: &FoundContainer<'_>, item: &ItemEntity) -> bool {
    let Ok(mut guard) = ContainerLockGuard::lock_all(&[own.parts[0].clone()]) else {
        return false;
    };
    let rest = add_item(&mut guard, None, own, item.get_item(), None);
    drop(guard);
    if rest.is_empty() {
        item.set_item(ItemStack::empty());
        item.set_removed(RemovalReason::Discarded);
        true
    } else {
        item.set_item(rest);
        false
    }
}

/// Vanilla `addItem(from, container, itemStack, direction)`: returns what did not fit.
fn add_item(
    guard: &mut ContainerLockGuard,
    from: Option<&FoundContainer<'_>>,
    container: &FoundContainer<'_>,
    mut stack: ItemStack,
    direction: Option<Direction>,
) -> ItemStack {
    let face_slots = direction.and_then(|direction| container.slots_for_face(guard, direction));
    let slots: SmallVec<[usize; 54]> = face_slots.map_or_else(
        || (0..container.size(guard)).collect(),
        |slots| slots.iter().copied().collect(),
    );
    for slot in slots {
        if stack.is_empty() {
            break;
        }
        stack = try_move_in_item(guard, from, container, stack, slot, direction);
    }
    stack
}

/// Vanilla `canPlaceItemInContainer`.
///
/// Vanilla also calls `canPlaceItemThroughFace` with a null direction for worldly
/// targets, but on hopper paths a null direction only reaches hopper targets,
/// which are not worldly, so the face check is skipped exactly when vanilla's is.
fn can_place_item_in_container(
    guard: &ContainerLockGuard,
    container: &FoundContainer<'_>,
    stack: &ItemStack,
    slot: usize,
    direction: Option<Direction>,
) -> bool {
    let (id, local) = container.locate(guard, slot);
    let target = part(guard, id);
    if !target.can_place_item(local, stack) {
        return false;
    }
    match direction {
        Some(direction) if container.slots_for_face(guard, direction).is_some() => {
            target.can_place_item_through_face(local, stack, direction)
        }
        _ => true,
    }
}

/// Vanilla `tryMoveInItem`.
fn try_move_in_item(
    guard: &mut ContainerLockGuard,
    from: Option<&FoundContainer<'_>>,
    container: &FoundContainer<'_>,
    mut stack: ItemStack,
    slot: usize,
    direction: Option<Direction>,
) -> ItemStack {
    if !can_place_item_in_container(guard, container, &stack, slot, direction) {
        return stack;
    }
    let was_empty = container.is_empty(guard);
    let mut success = false;
    if container.get_item(guard, slot).is_empty() {
        container.set_item(guard, slot, stack);
        stack = ItemStack::empty();
        success = true;
    } else if can_merge_items(container.get_item(guard, slot), &stack) {
        // Vanilla measures space with the moving stack's own limit, not the container's.
        let space = stack.max_stack_size() - container.get_item(guard, slot).count();
        let count = stack.count().min(space);
        stack.shrink(count);
        container.get_item_mut(guard, slot).grow(count);
        success = count > 0;
    }
    if success {
        if was_empty
            && let Some(target) = container.as_hopper()
            && !target.is_on_custom_cooldown()
        {
            let skip_tick = from
                .and_then(FoundContainer::as_hopper)
                .is_some_and(|source| target.ticked_game_time() >= source.ticked_game_time());
            target.set_cooldown(MOVE_ITEM_SPEED - i32::from(skip_tick));
        }
        container.set_changed(guard);
    }
    stack
}

/// Vanilla `canMergeItems`.
fn can_merge_items(a: &ItemStack, b: &ItemStack) -> bool {
    a.count() <= a.max_stack_size() && ItemStack::is_same_item_same_components(a, b)
}

/// Vanilla `getItemsAtAndAbove`: live item entities inside the suck area.
fn items_at_and_above(world: &Arc<World>, pos: BlockPos) -> Vec<SharedEntity> {
    let area = suck_aabb().translate(block_origin(pos));
    world.get_entities_of_class_matching(&area, |entity| {
        entity.is_alive() && entity.downcast_ref::<ItemEntity>().is_some()
    })
}

/// The block's minimum corner, as vanilla's `move(-pos)` offsets use it.
fn block_origin(pos: BlockPos) -> DVec3 {
    DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()))
}

/// Vanilla `getContainerAt(level, pos)` for block containers.
///
/// Vanilla combines chest halves when the block entity is a `ChestBlockEntity`
/// on a `ChestBlock`, which includes trapped chests.
fn container_at<'a>(world: &World, pos: BlockPos) -> Option<FoundContainer<'a>> {
    let state = world.get_block_state(pos);
    let block_entity = world.get_block_entity(pos)?;
    let container = block_entity.container_ref()?;
    if block_entity.downcast_ref::<ChestBlockEntity>().is_some()
        && BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_chest_block()
            .is_some()
    {
        let chest = ChestBlock::get_container(state, world, pos, true)?;
        return Some(FoundContainer {
            parts: chest.containers,
            hopper: None,
        });
    }
    let hopper = block_entity
        .downcast_ref::<HopperBlockEntity>()
        .is_some()
        .then(|| HopperHandle::Shared(Arc::clone(&block_entity)));
    Some(FoundContainer {
        parts: smallvec![container],
        hopper,
    })
}

/// Vanilla `HopperBlockEntity.getContainerAt` followed by `addItem(from, into, stack, direction)`,
/// as `DropperBlock.dispenseFrom` inserts into the container it faces.
///
/// Returns `None` when no container is at `pos`, otherwise the part of `stack` that did not fit.
pub(crate) fn add_item_to_container_at(
    world: &World,
    pos: BlockPos,
    from: &ContainerRef,
    stack: ItemStack,
    direction: Direction,
) -> Option<ItemStack> {
    let target = container_at(world, pos)?;
    let own = FoundContainer {
        parts: smallvec![from.clone()],
        hopper: None,
    };
    let Some(mut guard) = lock_with(&own, &target) else {
        return Some(stack);
    };
    Some(add_item(
        &mut guard,
        Some(&own),
        &target,
        stack,
        Some(direction),
    ))
}

/// The locked container vanilla `HopperBlockEntity.getContainerAt` found, for callers
/// that insert into it several times, as `CrafterBlock.dispenseItem` does.
pub(crate) struct ContainerInsertion<'g, 'a> {
    guard: &'g mut ContainerLockGuard,
    from: &'g FoundContainer<'a>,
    target: &'g FoundContainer<'a>,
    direction: Direction,
}

impl ContainerInsertion<'_, '_> {
    /// Vanilla `Container.getMaxStackSize(stack)` of the target.
    pub(crate) fn max_stack_size_for(&self, stack: &ItemStack) -> i32 {
        self.target
            .parts
            .first()
            .and_then(|part| self.guard.get(part.container_id()))
            .map_or(0, |container| container.get_max_stack_size_for_item(stack))
    }

    /// Vanilla `HopperBlockEntity.addItem(from, into, stack, direction)`: returns what did
    /// not fit.
    pub(crate) fn add_item(&mut self, stack: ItemStack) -> ItemStack {
        add_item(
            self.guard,
            Some(self.from),
            self.target,
            stack,
            Some(self.direction),
        )
    }
}

/// Runs `insert` against the container at `pos`, or returns `None` when there is none.
pub(crate) fn with_container_at<T>(
    world: &World,
    pos: BlockPos,
    from: &ContainerRef,
    direction: Direction,
    insert: impl FnOnce(&mut ContainerInsertion<'_, '_>) -> T,
) -> Option<T> {
    let target = container_at(world, pos)?;
    let own = FoundContainer {
        parts: smallvec![from.clone()],
        hopper: None,
    };
    let mut guard = lock_with(&own, &target)?;
    Some(insert(&mut ContainerInsertion {
        guard: &mut guard,
        from: &own,
        target: &target,
        direction,
    }))
}

/// Vanilla `HopperBlockEntity.entityInside`.
pub(crate) fn entity_inside(
    world: &Arc<World>,
    pos: BlockPos,
    state: BlockStateId,
    entity: &dyn Entity,
    hopper: &HopperBlockEntity,
) {
    let Some(item) = entity.downcast_ref::<ItemEntity>() else {
        return;
    };
    if item.get_item().is_empty() {
        return;
    }
    if entity
        .bounding_box()
        .translate(-block_origin(pos))
        .intersects(suck_aabb())
    {
        try_move_items(world, pos, state, hopper, PullSource::Entity(item));
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{
        blocks::properties::{BlockStateProperties, ChestType},
        init_vanilla_registry, vanilla_blocks,
    };
    use steel_utils::{ChunkPos, Direction, types::UpdateFlags};

    use super::*;
    use crate::{
        behavior::init_behaviors,
        block_entity::init_block_entities,
        test_support::{fresh_test_world, insert_ready_full_chunk},
    };

    #[test]
    fn container_at_combines_trapped_chest_halves() {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world("hopper_trapped_double_chest");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pos = BlockPos::new(5, 64, 5);
        for (half_pos, kind) in [(pos, ChestType::Left), (pos.east(), ChestType::Right)] {
            let state = vanilla_blocks::TRAPPED_CHEST
                .default_state()
                .set_value(&BlockStateProperties::HORIZONTAL_FACING, Direction::North)
                .set_value(&BlockStateProperties::CHEST_TYPE, kind);
            assert!(world.set_block(half_pos, state, UpdateFlags::UPDATE_NONE));
        }

        let found = container_at(world, pos).expect("trapped chest container");

        assert_eq!(found.parts.len(), 2);
    }
}
