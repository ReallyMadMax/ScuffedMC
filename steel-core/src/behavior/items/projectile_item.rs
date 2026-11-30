//! Vanilla `ProjectileItem`: items a dispenser launches as projectiles.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_utils::Direction;

use crate::behavior::dispense::{BlockSource, dispense_position_with};
use crate::entity::projectile::triangle_random;
use crate::entity::{Entity, SharedEntity, ThrowableItemProjectile};
use crate::world::World;

/// Vanilla `DispenseConfig.DEFAULT` position scale.
const DEFAULT_POSITION_SCALE: f64 = 0.7;
/// Vanilla `DispenseConfig.DEFAULT` lifts projectiles a tenth of a block.
const DEFAULT_POSITION_LIFT: f64 = 0.1;
/// Vanilla `DispenseConfig.DEFAULT.uncertainty`.
pub const DEFAULT_DISPENSE_UNCERTAINTY: f32 = 6.0;
/// Vanilla `DispenseConfig.DEFAULT.power`.
pub const DEFAULT_DISPENSE_POWER: f32 = 1.1;

/// Vanilla `FireChargeItem` / `WindChargeItem` triangle spread on each axis of the launch
/// direction.
const CHARGE_DIRECTION_SPREAD: f64 = 0.114_850_000_000_000_01;
/// Vanilla `FireChargeItem` / `WindChargeItem` dispense position scale.
const CHARGE_POSITION_SCALE: f64 = 1.0;
/// Vanilla `FireChargeItem` / `WindChargeItem` dispense uncertainty.
const CHARGE_DISPENSE_UNCERTAINTY: f32 = 6.666_666_5;
/// Vanilla `FireChargeItem` / `WindChargeItem` dispense power.
const CHARGE_DISPENSE_POWER: f32 = 1.0;

/// Vanilla `ProjectileItem.PositionFunction`.
pub type DispensePositionFunction = fn(&BlockSource<'_>, Direction) -> DVec3;

fn default_position(source: &BlockSource<'_>, _direction: Direction) -> DVec3 {
    dispense_position_with(
        source,
        DEFAULT_POSITION_SCALE,
        DVec3::new(0.0, DEFAULT_POSITION_LIFT, 0.0),
    )
}

fn charge_position(source: &BlockSource<'_>, _direction: Direction) -> DVec3 {
    dispense_position_with(source, CHARGE_POSITION_SCALE, DVec3::ZERO)
}

/// Vanilla `FireChargeItem` / `WindChargeItem.asProjectile`: the dispenser facing, jittered
/// by a triangle spread on each axis.
#[must_use]
pub fn charge_direction(direction: Direction) -> DVec3 {
    let step = DVec3::from(direction.offset_vec());
    DVec3::new(
        triangle_random(step.x, CHARGE_DIRECTION_SPREAD),
        triangle_random(step.y, CHARGE_DIRECTION_SPREAD),
        triangle_random(step.z, CHARGE_DIRECTION_SPREAD),
    )
}

/// Vanilla `FireChargeItem` / `WindChargeItem.createDispenseConfig`, with `event` as the
/// dispense sound.
#[must_use]
pub const fn charge_dispense_config(event: i32) -> DispenseConfig {
    DispenseConfig {
        position: charge_position,
        uncertainty: CHARGE_DISPENSE_UNCERTAINTY,
        power: CHARGE_DISPENSE_POWER,
        override_dispense_event: Some(event),
    }
}

/// Vanilla `ProjectileItem.DispenseConfig`.
#[derive(Clone, Copy)]
pub struct DispenseConfig {
    /// Where the projectile spawns.
    pub position: DispensePositionFunction,
    /// Shot uncertainty.
    pub uncertainty: f32,
    /// Shot power.
    pub power: f32,
    /// Level event replacing `SOUND_DISPENSER_PROJECTILE_LAUNCH`.
    pub override_dispense_event: Option<i32>,
}

impl DispenseConfig {
    /// Vanilla `DispenseConfig.DEFAULT`.
    pub const DEFAULT: Self = Self {
        position: default_position,
        uncertainty: DEFAULT_DISPENSE_UNCERTAINTY,
        power: DEFAULT_DISPENSE_POWER,
        override_dispense_event: None,
    };
}

/// Vanilla `ProjectileItem`.
pub trait ProjectileItem: Send + Sync {
    /// Vanilla `asProjectile`: the unspawned projectile a dispenser launches.
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        direction: Direction,
    ) -> SharedEntity;

    /// Vanilla `createDispenseConfig`.
    fn dispense_config(&self) -> DispenseConfig {
        DispenseConfig::DEFAULT
    }
}

/// Vanilla `ThrowableItemProjectile(type, x, y, z, level, itemStack)`: carries the thrown item.
pub(crate) fn throwable_item_projectile<E>(entity: E, stack: &ItemStack) -> SharedEntity
where
    E: ThrowableItemProjectile + Entity + 'static,
{
    entity.set_item_clamped(stack.clone());
    Arc::new(entity)
}
