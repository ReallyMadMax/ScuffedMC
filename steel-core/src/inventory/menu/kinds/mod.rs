//! Vanilla menu kind implementations.

mod abstract_mount_inventory_menu;
mod anvil_menu;
mod basic_menu;
mod beacon_menu;
mod block_chest_menu;
mod brewing_stand_menu;
mod cartography_table_menu;
mod crafter_menu;
mod crafting_menu;
mod dispenser_menu;
mod enchantment_menu;
mod ender_chest_menu;
mod furnace_menu;
mod generic_9x_menu;
mod grindstone_menu;
mod hopper_menu;
mod horse_inventory_menu;
mod inventory_menu;
mod lectern_menu;
mod loom_menu;
mod merchant_menu;
mod nautilus_inventory_menu;
mod shulker_box_menu;
mod smithing_menu;
mod stonecutter_menu;

pub use abstract_mount_inventory_menu::{
    AbstractMountInventoryKind, HasInventoryChanged, SLOT_BODY_ARMOR, SLOT_INVENTORY_START,
    SLOT_SADDLE,
};
pub use anvil_menu::{AnvilKind, anvil};
pub use basic_menu::BasicKind;
pub use beacon_menu::{BeaconKind, beacon};
pub(crate) use block_chest_menu::block_chest;
pub use brewing_stand_menu::{BrewingStandKind, brewing_stand};
pub use cartography_table_menu::{CartographyTableKind, cartography_table};
pub use crafter_menu::{CrafterKind, crafter_menu};
pub use crafting_menu::{CraftingKind, crafting};
pub use dispenser_menu::{DispenserKind, dispenser_menu};
pub use enchantment_menu::{EnchantmentKind, enchantment};
pub use ender_chest_menu::{EnderChestKind, ender_chest};
pub use furnace_menu::{FurnaceMenuKind, furnace_menu};
pub(crate) use generic_9x_menu::generic_9x_menu_with_kind;
pub use generic_9x_menu::{Generic9xKind, generic_9x_menu};
pub use grindstone_menu::{GrindstoneKind, grindstone};
pub use hopper_menu::{HopperKind, hopper};
pub use horse_inventory_menu::{horse_inventory_menu, open_horse_inventory};
pub use inventory_menu::{INVENTORY_MENU_CONTAINER_ID, InventoryKind, inventory_menu};
pub use lectern_menu::{LecternKind, lectern};
pub use loom_menu::{LoomKind, loom};
pub use merchant_menu::{MerchantKind, merchant};
pub(crate) use merchant_menu::{MerchantTradeState, PAYMENT1_SLOT, PAYMENT2_SLOT};
pub use nautilus_inventory_menu::{nautilus_inventory_menu, open_nautilus_inventory};
pub use shulker_box_menu::{ShulkerBoxKind, shulker_box};
pub use smithing_menu::{SmithingKind, smithing};
pub use stonecutter_menu::{StonecutterKind, stonecutter};
