//! Vanilla dispenser item behaviors (`net.minecraft.core.dispenser`).
//!
//! Mirrors vanilla's `DispenserBlock.DISPENSER_REGISTRY`: behaviors are registered per item,
//! and unregistered items fall back like `DispenserBlock.getDefaultDispenseMethod`.

mod brush;
mod default;
mod projectile;
mod world_effects;

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{REGISTRY, RegistryEntry as _, RegistryExt as _, vanilla_items};
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::block_entity::entities::DispenserBlockEntity;
use crate::world::World;

pub use brush::BrushDispenseBehavior;
pub use default::{
    DefaultDispense, DefaultDispenseItemBehavior, Dispensed, dispense_position,
    dispense_position_with, play_default_animation, play_default_sound, spawn_item,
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
    // TODO: Return `EquipmentDispenseItemBehavior` for equippable items,
    // `SulfurCubeBlockDispenseItemBehavior` for `sulfur_cube_swallowable` items, and
    // `SpawnEggItemBehavior` for spawn eggs with entity data, once those are ported.
    fn default_dispense_method(_stack: &ItemStack) -> &'static dyn DispenseItemBehavior {
        &DefaultDispenseItemBehavior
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
// TODO: Register vanilla's remaining per-item behaviors (projectiles, buckets, boats,
// minecarts, shulker boxes, ...) as they are ported.
pub(super) fn register_dispense_behaviors(registry: &mut DispenseBehaviorRegistry) {
    // TODO: Add experience bottles once their item implements `ProjectileItem`.
    for item in [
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
}
