//! Vanilla `InventoryCarrier`: a mob that carries a small inventory of picked-up items.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::item_stack::ItemStack;
use steel_utils::ChunkPos;
use steel_utils::locks::SyncMutex;

use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, Mob, RemovalReason};
use crate::inventory::container::SimpleContainer;
use crate::world::World;

/// Vanilla `InventoryCarrier.TAG_INVENTORY`.
pub const TAG_INVENTORY: &str = "Inventory";

/// A mob with an inventory it fills with items it picks up.
pub trait InventoryCarrier: Mob {
    fn inventory(&self) -> &SyncMutex<SimpleContainer>;

    /// Vanilla's static `InventoryCarrier.pickUpItem`: takes as much of `item_entity` as
    /// fits into the inventory, for mobs that override [`Mob::pick_up_item`] with it.
    fn pick_up_item_into_inventory(&self, world: &World, item_entity: &ItemEntity) {
        let item_stack = item_entity.get_item();
        if !self.wants_to_pick_up(&item_stack) {
            return;
        }

        let remainder = {
            let mut inventory = self.inventory().lock();
            if !inventory.can_add_item(&item_stack) {
                return;
            }
            inventory.add_item(&item_stack)
        };
        // TODO(advancements): vanilla calls `Mob.onItemPickup` first, which fires the
        // THROWN_ITEM_PICKED_UP_BY_ENTITY criterion.
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(
                item_entity.id(),
                self.id(),
                item_stack.count() - remainder.count(),
            ),
            None,
        );
        if remainder.is_empty() {
            item_entity.set_removed(RemovalReason::Discarded);
        } else {
            item_entity.set_item(remainder);
        }
    }

    /// Loads the inventory from the `Inventory` list, keeping the stacks that decode.
    fn read_inventory_from_tag(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let Some(list) = nbt.list(TAG_INVENTORY) else {
            return;
        };
        let items: Vec<ItemStack> = list.compounds().map_or_else(Vec::new, |compounds| {
            compounds
                .into_iter()
                .filter_map(|item| ItemStack::from_borrowed_compound(&item))
                .collect()
        });
        self.inventory().lock().replace_with_item_list(items);
    }

    /// Saves the inventory's non-empty stacks as the `Inventory` list.
    fn write_inventory_to_tag(&self, nbt: &mut NbtCompound) {
        let items: Vec<NbtCompound> = self
            .inventory()
            .lock()
            .store_as_item_list()
            .iter()
            .filter_map(|item| match item.to_nbt_tag_ref() {
                NbtTag::Compound(item) => Some(item),
                _ => None,
            })
            .collect();
        nbt.insert(
            TAG_INVENTORY,
            NbtTag::List(if items.is_empty() {
                NbtList::Empty
            } else {
                NbtList::Compound(items)
            }),
        );
    }
}
