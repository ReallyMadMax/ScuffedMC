//! Vanilla `NautilusInventoryMenu` and `ServerPlayer.openNautilusInventory`.
//!
//! Layout: slot 0 is the saddle, 1 the body armor, then the player's main inventory and
//! hotbar; a nautilus has no chest.

use std::sync::Arc;

use steel_utils::locks::Shared;

use super::BasicKind;
use super::abstract_mount_inventory_menu::AbstractMountInventoryKind;
use crate::entity::SharedEntity;
use crate::inventory::prelude::*;
use crate::inventory::slots::ArmorSlot;
use crate::player::player_inventory::PlayerInventory;

/// Opens `nautilus_entity`'s inventory to `player` (vanilla
/// `ServerPlayer.openNautilusInventory`).
pub fn open_nautilus_inventory(player: &Player, nautilus_entity: &SharedEntity) {
    let Some(nautilus) = nautilus_entity.as_abstract_nautilus() else {
        return;
    };
    let Ok(wire_columns) = i32::try_from(nautilus.inventory_columns()) else {
        return;
    };
    let inventory = Arc::clone(&player.inventory);
    let nautilus_entity = Arc::clone(nautilus_entity);
    player.open_mount_menu(wire_columns, nautilus_entity.id(), move |context| {
        nautilus_inventory_menu(inventory, context.container_id, &nautilus_entity)
    });
}

/// Builds the nautilus inventory menu over `nautilus_entity`'s saddle and body armor.
#[must_use]
pub fn nautilus_inventory_menu(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    nautilus_entity: &SharedEntity,
) -> Menu {
    let mut builder = MenuBuilder::new(None, container_id);
    let Some(nautilus) = nautilus_entity.as_abstract_nautilus() else {
        builder.player_inventory(&inventory);
        return builder.build(BasicKind);
    };
    let base = nautilus.abstract_nautilus_base();
    let equipment: ContainerRef = base.equipment().into();
    for slot in [EquipmentSlot::Saddle, EquipmentSlot::Body] {
        let owner = Arc::clone(nautilus_entity);
        builder.section_at(
            equipment.clone(),
            [slot.index()],
            SectionKind::custom(move |container, index| {
                Box::new(ArmorSlot::for_owner(container.clone(), index, slot, &owner))
            }),
        );
    }
    let mount_container: ContainerRef = (&base.inventory()).into();
    builder.player_inventory(&inventory);
    builder.build(AbstractMountInventoryKind::new(
        nautilus_entity,
        mount_container,
        0,
        |mount, container| {
            mount
                .as_abstract_nautilus()
                .is_none_or(|nautilus| nautilus.has_inventory_changed(container))
        },
    ))
}
