//! Vanilla dispenser item behaviors (`net.minecraft.core.dispenser`).
//!
//! Mirrors vanilla's `DispenserBlock.DISPENSER_REGISTRY`: behaviors are registered per item,
//! and unregistered items fall back like `DispenserBlock.getDefaultDispenseMethod`.

mod block_targets;
mod brush;
mod default;
mod entity_targets;
mod projectile;
mod world_effects;

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryEntry as _, RegistryExt as _, TaggedRegistryExt as _, vanilla_blocks,
    vanilla_entities, vanilla_items,
};
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::block_entity::entities::DispenserBlockEntity;
use crate::world::World;

pub use block_targets::{FlintAndSteelDispenseBehavior, ShulkerBoxDispenseBehavior};
pub use brush::BrushDispenseBehavior;
pub use default::{
    DefaultDispense, DefaultDispenseItemBehavior, Dispensed, dispense_position,
    dispense_position_with, play_default_animation, play_default_sound, spawn_item,
};
pub use entity_targets::{
    BoatDispenseBehavior, EquipmentDispenseBehavior, SulfurCubeBlockDispenseBehavior,
};
pub use projectile::ProjectileDispenseBehavior;
pub use world_effects::{
    BoneMealDispenseBehavior, CarvedPumpkinDispenseBehavior, TntDispenseBehavior,
    WitherSkullDispenseBehavior,
};

/// Vanilla `BlockSource`: the dispenser a behavior dispenses from.
pub struct BlockSource<'a> {
    /// The dispenser's world.
    pub world: &'a Arc<World>,
    /// The dispenser's position.
    pub pos: BlockPos,
    /// The dispenser's block state when it fired.
    pub state: BlockStateId,
    /// The dispenser's block entity.
    pub block_entity: &'a DispenserBlockEntity,
}

impl BlockSource<'_> {
    /// Vanilla `BlockSource.center`.
    #[must_use]
    pub fn center(&self) -> DVec3 {
        self.pos.get_center()
    }

    /// The dispenser's `FACING`.
    #[must_use]
    pub fn facing(&self) -> Direction {
        self.state.get_value(&BlockStateProperties::FACING)
    }
}

/// Vanilla `DispenseItemBehavior`.
pub trait DispenseItemBehavior: Send + Sync {
    /// Vanilla `dispense`: dispenses from `stack` and returns what the slot keeps.
    fn dispense(&self, source: &BlockSource<'_>, stack: ItemStack) -> ItemStack;
}

/// Vanilla `DispenserBlock.DISPENSER_REGISTRY`, indexed by item registry id.
pub struct DispenseBehaviorRegistry {
    behaviors: Vec<Option<Box<dyn DispenseItemBehavior>>>,
}

impl DispenseBehaviorRegistry {
    /// Creates an empty registry; unregistered items use the vanilla fallbacks.
    #[must_use]
    pub fn new() -> Self {
        Self {
            behaviors: (0..REGISTRY.items.len()).map(|_| None).collect(),
        }
    }

    /// Vanilla `DispenserBlock.registerBehavior`.
    pub fn register(&mut self, item: ItemRef, behavior: Box<dyn DispenseItemBehavior>) {
        self.behaviors[item.id()] = Some(behavior);
    }

    /// Vanilla `DispenserBlock.getDispenseMethod`.
    #[must_use]
    pub fn get_dispense_method(&self, stack: &ItemStack) -> &dyn DispenseItemBehavior {
        self.behaviors
            .get(stack.item().id())
            .and_then(Option::as_deref)
            .unwrap_or_else(|| Self::default_dispense_method(stack))
    }

    /// Vanilla `DispenserBlock.getDefaultDispenseMethod`.
    // TODO: Return `SpawnEggItemBehavior` for spawn eggs with entity data once it is ported.
    fn default_dispense_method(stack: &ItemStack) -> &'static dyn DispenseItemBehavior {
        if stack.get_equippable().is_some() {
            &EquipmentDispenseBehavior
        } else if REGISTRY
            .items
            .is_in_tag(stack.item(), &ItemTag::SULFUR_CUBE_SWALLOWABLE)
        {
            &SulfurCubeBlockDispenseBehavior
        } else {
            &DefaultDispenseItemBehavior
        }
    }
}

impl Default for DispenseBehaviorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Lazily initialized [`DispenseBehaviorRegistry`].
pub struct DispenseBehaviorLock(pub(super) OnceLock<DispenseBehaviorRegistry>);

impl Deref for DispenseBehaviorLock {
    type Target = DispenseBehaviorRegistry;

    fn deref(&self) -> &Self::Target {
        self.0.get().expect("Dispense behaviors not initialized")
    }
}

/// Global dispense behavior registry.
pub static DISPENSE_BEHAVIORS: DispenseBehaviorLock = DispenseBehaviorLock(OnceLock::new());

/// Vanilla `DispenseItemBehavior.bootstrap`.
// TODO: Register vanilla's remaining per-item behaviors (armor stand, chests on chested
// horses, buckets, glowstone, shears, honeycomb, water potions, minecarts) as they are ported.
pub(super) fn register_dispense_behaviors(registry: &mut DispenseBehaviorRegistry) {
    // TODO: Add experience bottles once their item implements `ProjectileItem`.
    for item in [
        &vanilla_items::TRIDENT,
        &vanilla_items::ARROW,
        &vanilla_items::TIPPED_ARROW,
        &vanilla_items::SPECTRAL_ARROW,
        &vanilla_items::EGG,
        &vanilla_items::BLUE_EGG,
        &vanilla_items::BROWN_EGG,
        &vanilla_items::SNOWBALL,
        &vanilla_items::SPLASH_POTION,
        &vanilla_items::LINGERING_POTION,
        &vanilla_items::FIREWORK_ROCKET,
        &vanilla_items::FIRE_CHARGE,
        &vanilla_items::WIND_CHARGE,
    ] {
        match ProjectileDispenseBehavior::new(item) {
            Some(behavior) => registry.register(item, Box::new(behavior)),
            None => log::error!("{} has no `ProjectileItem` behavior", item.key),
        }
    }
    registry.register(
        &vanilla_items::BONE_MEAL,
        Box::new(BoneMealDispenseBehavior),
    );
    registry.register(&vanilla_items::TNT, Box::new(TntDispenseBehavior));
    registry.register(
        &vanilla_items::CARVED_PUMPKIN,
        Box::new(CarvedPumpkinDispenseBehavior),
    );
    registry.register(
        &vanilla_items::WITHER_SKELETON_SKULL,
        Box::new(WitherSkullDispenseBehavior),
    );
    registry.register(&vanilla_items::BRUSH, Box::new(BrushDispenseBehavior));
    registry.register(
        &vanilla_items::FLINT_AND_STEEL,
        Box::new(FlintAndSteelDispenseBehavior),
    );
    register_boats(registry);
    register_shulker_boxes(registry);
}

/// Vanilla's `BoatDispenseItemBehavior` registrations, one per boat and raft.
fn register_boats(registry: &mut DispenseBehaviorRegistry) {
    for (boat, entity_type) in [
        (&vanilla_items::OAK_BOAT, &vanilla_entities::OAK_BOAT),
        (&vanilla_items::SPRUCE_BOAT, &vanilla_entities::SPRUCE_BOAT),
        (&vanilla_items::BIRCH_BOAT, &vanilla_entities::BIRCH_BOAT),
        (&vanilla_items::JUNGLE_BOAT, &vanilla_entities::JUNGLE_BOAT),
        (
            &vanilla_items::DARK_OAK_BOAT,
            &vanilla_entities::DARK_OAK_BOAT,
        ),
        (&vanilla_items::ACACIA_BOAT, &vanilla_entities::ACACIA_BOAT),
        (&vanilla_items::CHERRY_BOAT, &vanilla_entities::CHERRY_BOAT),
        (
            &vanilla_items::MANGROVE_BOAT,
            &vanilla_entities::MANGROVE_BOAT,
        ),
        (&vanilla_items::POPLAR_BOAT, &vanilla_entities::POPLAR_BOAT),
        (
            &vanilla_items::PALE_OAK_BOAT,
            &vanilla_entities::PALE_OAK_BOAT,
        ),
        (&vanilla_items::BAMBOO_RAFT, &vanilla_entities::BAMBOO_RAFT),
        (
            &vanilla_items::OAK_CHEST_BOAT,
            &vanilla_entities::OAK_CHEST_BOAT,
        ),
        (
            &vanilla_items::SPRUCE_CHEST_BOAT,
            &vanilla_entities::SPRUCE_CHEST_BOAT,
        ),
        (
            &vanilla_items::BIRCH_CHEST_BOAT,
            &vanilla_entities::BIRCH_CHEST_BOAT,
        ),
        (
            &vanilla_items::JUNGLE_CHEST_BOAT,
            &vanilla_entities::JUNGLE_CHEST_BOAT,
        ),
        (
            &vanilla_items::DARK_OAK_CHEST_BOAT,
            &vanilla_entities::DARK_OAK_CHEST_BOAT,
        ),
        (
            &vanilla_items::ACACIA_CHEST_BOAT,
            &vanilla_entities::ACACIA_CHEST_BOAT,
        ),
        (
            &vanilla_items::CHERRY_CHEST_BOAT,
            &vanilla_entities::CHERRY_CHEST_BOAT,
        ),
        (
            &vanilla_items::MANGROVE_CHEST_BOAT,
            &vanilla_entities::MANGROVE_CHEST_BOAT,
        ),
        (
            &vanilla_items::POPLAR_CHEST_BOAT,
            &vanilla_entities::POPLAR_CHEST_BOAT,
        ),
        (
            &vanilla_items::PALE_OAK_CHEST_BOAT,
            &vanilla_entities::PALE_OAK_CHEST_BOAT,
        ),
        (
            &vanilla_items::BAMBOO_CHEST_RAFT,
            &vanilla_entities::BAMBOO_CHEST_RAFT,
        ),
    ] {
        registry.register(boat, Box::new(BoatDispenseBehavior::new(entity_type)));
    }
}

/// Vanilla's `ShulkerBoxDispenseBehavior` registrations, one per shulker box.
fn register_shulker_boxes(registry: &mut DispenseBehaviorRegistry) {
    for (shulker_box, block) in [
        (&vanilla_items::SHULKER_BOX, &vanilla_blocks::SHULKER_BOX),
        (
            &vanilla_items::WHITE_SHULKER_BOX,
            &vanilla_blocks::WHITE_SHULKER_BOX,
        ),
        (
            &vanilla_items::ORANGE_SHULKER_BOX,
            &vanilla_blocks::ORANGE_SHULKER_BOX,
        ),
        (
            &vanilla_items::MAGENTA_SHULKER_BOX,
            &vanilla_blocks::MAGENTA_SHULKER_BOX,
        ),
        (
            &vanilla_items::LIGHT_BLUE_SHULKER_BOX,
            &vanilla_blocks::LIGHT_BLUE_SHULKER_BOX,
        ),
        (
            &vanilla_items::YELLOW_SHULKER_BOX,
            &vanilla_blocks::YELLOW_SHULKER_BOX,
        ),
        (
            &vanilla_items::LIME_SHULKER_BOX,
            &vanilla_blocks::LIME_SHULKER_BOX,
        ),
        (
            &vanilla_items::PINK_SHULKER_BOX,
            &vanilla_blocks::PINK_SHULKER_BOX,
        ),
        (
            &vanilla_items::GRAY_SHULKER_BOX,
            &vanilla_blocks::GRAY_SHULKER_BOX,
        ),
        (
            &vanilla_items::LIGHT_GRAY_SHULKER_BOX,
            &vanilla_blocks::LIGHT_GRAY_SHULKER_BOX,
        ),
        (
            &vanilla_items::CYAN_SHULKER_BOX,
            &vanilla_blocks::CYAN_SHULKER_BOX,
        ),
        (
            &vanilla_items::PURPLE_SHULKER_BOX,
            &vanilla_blocks::PURPLE_SHULKER_BOX,
        ),
        (
            &vanilla_items::BLUE_SHULKER_BOX,
            &vanilla_blocks::BLUE_SHULKER_BOX,
        ),
        (
            &vanilla_items::BROWN_SHULKER_BOX,
            &vanilla_blocks::BROWN_SHULKER_BOX,
        ),
        (
            &vanilla_items::GREEN_SHULKER_BOX,
            &vanilla_blocks::GREEN_SHULKER_BOX,
        ),
        (
            &vanilla_items::RED_SHULKER_BOX,
            &vanilla_blocks::RED_SHULKER_BOX,
        ),
        (
            &vanilla_items::BLACK_SHULKER_BOX,
            &vanilla_blocks::BLACK_SHULKER_BOX,
        ),
    ] {
        registry.register(
            shulker_box,
            Box::new(ShulkerBoxDispenseBehavior::new(block)),
        );
    }
}

#[cfg(test)]
mod tests;
