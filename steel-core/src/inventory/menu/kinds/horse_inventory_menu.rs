//! Vanilla `HorseInventoryMenu` and `ServerPlayer.openHorseInventory`.
//!
//! Layout: slot 0 is the saddle, 1 the body armor, then the mount's chest (its columns
//! times three rows, row-major), then the player's main inventory and hotbar.

use std::sync::Arc;

use steel_utils::locks::Shared;

use super::BasicKind;
use super::abstract_mount_inventory_menu::AbstractMountInventoryKind;
use crate::entity::SharedEntity;
use crate::inventory::prelude::*;
use crate::inventory::slots::ArmorSlot;
use crate::player::player_inventory::PlayerInventory;

/// Opens `horse`'s inventory to `player` (vanilla `ServerPlayer.openHorseInventory`).
pub fn open_horse_inventory(player: &Player, horse_entity: &SharedEntity) {
    let Some(horse) = horse_entity.as_abstract_horse() else {
        return;
    };
    let columns = horse.inventory_columns();
    let Ok(wire_columns) = i32::try_from(columns) else {
        return;
    };
    let inventory = Arc::clone(&player.inventory);
    let horse_entity = Arc::clone(horse_entity);
    player.open_mount_menu(wire_columns, horse_entity.id(), move |context| {
        horse_inventory_menu(inventory, context.container_id, &horse_entity)
    });
}

/// Builds the horse inventory menu over `horse_entity`'s equipment and chest.
#[must_use]
pub fn horse_inventory_menu(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    horse_entity: &SharedEntity,
) -> Menu {
    let mut builder = MenuBuilder::new(None, container_id);
    let Some(horse) = horse_entity.as_abstract_horse() else {
        builder.player_inventory(&inventory);
        return builder.build(BasicKind);
    };
    let equipment: ContainerRef = horse.abstract_horse_base().equipment().into();
    let saddle_owner = Arc::clone(horse_entity);
    builder.section_at(
        equipment.clone(),
        [EquipmentSlot::Saddle.index()],
        SectionKind::custom(move |container, index| {
            Box::new(ArmorSlot::for_owner(
                container.clone(),
                index,
                EquipmentSlot::Saddle,
                &saddle_owner,
            ))
        }),
    );
    let body_owner = Arc::clone(horse_entity);
    builder.section_at(
        equipment,
        [EquipmentSlot::Body.index()],
        SectionKind::custom(move |container, index| {
            Box::new(ArmorSlot::for_owner(
                container.clone(),
                index,
                EquipmentSlot::Body,
                &body_owner,
            ))
        }),
    );
    let mount_container: ContainerRef = (&horse.inventory()).into();
    let mount_container_size = horse.inventory_size();
    if mount_container_size > 0 {
        builder.section(mount_container.clone(), mount_container_size);
    }
    builder.player_inventory(&inventory);
    builder.build(AbstractMountInventoryKind::new(
        horse_entity,
        mount_container,
        mount_container_size,
        |mount, container| {
            mount
                .as_abstract_horse()
                .is_none_or(|horse| horse.has_inventory_changed(container))
        },
    ))
}
