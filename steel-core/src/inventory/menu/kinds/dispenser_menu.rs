//! Dispenser and dropper menu (vanilla `DispenserMenu`, menu type `generic_3x3`).
//!
//! Layout: slots 0-8 are the 3x3 container, 9-35 the main inventory, 36-44 the hotbar.

use steel_registry::vanilla_menu_types;

use crate::block_entity::entities::DISPENSER_SLOTS;
use crate::inventory::prelude::*;
use crate::player::player_inventory::PlayerInventory;

/// Builds the dispenser menu over a dispenser or dropper container.
#[must_use]
pub fn dispenser_menu(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    container: ContainerRef,
) -> Menu {
    let mut builder = MenuBuilder::new(&vanilla_menu_types::GENERIC_3X3, container_id);
    let dispenser = builder.section(&container, DISPENSER_SLOTS);
    let player = builder.player_inventory(&inventory);

    // Vanilla `DispenserMenu.quickMoveStack`.
    builder.route(dispenser, player.all(), FillDirection::Backward);
    builder.route(player.all(), dispenser, FillDirection::Forward);

    builder.build(DispenserKind { container })
}

/// Per-menu dispenser state: the backing container for validity and opener tracking.
pub struct DispenserKind {
    container: ContainerRef,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for DispenserKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/dispenser");
}

impl MenuKind for DispenserKind {
    fn opened_containers(&self) -> smallvec::SmallVec<[ContainerId; 2]> {
        smallvec::smallvec![self.container.container_id()]
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        self.container.still_valid(player)
    }
}
