//! Brain sensors (vanilla `world/entity/ai/sensing`).
//!
//! Vanilla's targeting helpers read shared static `TargetingConditions` whose range
//! every sensor tick overwrites with that body's follow range, so a lazily tested
//! memory sees whichever body ticked last. Steel builds the conditions from the
//! querying body's own follow range instead.

mod adult;
mod axolotl_attackables;
mod frog_attackables;
mod hurt_by;
mod is_in_water;
mod mob_sensor;
mod nearest_item;
mod nearest_living_entities;
mod nearest_visible_living_entity;
mod player;
mod tempting;
// Villager sensors (slot3).
mod golem;
mod nearest_bed;
mod villager_babies;
mod villager_hostiles;

use std::sync::Arc;

pub use adult::{AdultSensor, AdultSensorAnyType};
pub use axolotl_attackables::AxolotlAttackablesSensor;
pub use frog_attackables::FrogAttackablesSensor;
pub use hurt_by::HurtBySensor;
pub use is_in_water::IsInWaterSensor;
pub use mob_sensor::MobSensor;
pub use nearest_item::NearestItemSensor;
pub use nearest_living_entities::NearestLivingEntitySensor;
pub use nearest_visible_living_entity::NearestVisibleLivingEntitySensor;
pub use player::PlayerSensor;
// Villager sensor exports, group B.
pub use golem::GolemSensor;
// End of group B sensor exports.
use steel_registry::vanilla_attributes;
use steel_utils::Identifier;

use super::memory::{self, MemoryKey};
use crate::entity::ai::brain::sensing::tempting::{
    food_temptations, frog_temptations, nautilus_temptations,
};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{LivingEntity, Mob, PathfinderMob};
use crate::world::World;

/// Vanilla `Sensor.DEFAULT_SCAN_RATE`, in ticks.
pub const DEFAULT_SCAN_RATE: i32 = 20;

/// Periodically refreshes brain memories from the world (vanilla `Sensor`).
pub trait Sensor<E: ?Sized>: Send + Sync {
    /// Ticks between scans.
    fn scan_rate(&self) -> i32 {
        DEFAULT_SCAN_RATE
    }

    /// The memories this sensor writes; the brain registers them.
    fn requires(&self) -> Vec<MemoryKey>;

    /// Scans the world and updates the body's memories.
    fn do_tick(&mut self, world: &Arc<World>, body: &E);
}

/// A named sensor factory (vanilla `SensorType`).
pub struct SensorType<E: ?Sized> {
    id: Identifier,
    create: fn() -> Box<dyn Sensor<E>>,
}

impl<E: ?Sized> SensorType<E> {
    /// A sensor type created by `create`.
    #[must_use]
    pub const fn new(id: Identifier, create: fn() -> Box<dyn Sensor<E>>) -> Self {
        Self { id, create }
    }

    /// The registry identifier, e.g. `minecraft:nearest_players`.
    #[must_use]
    pub const fn id(&self) -> &Identifier {
        &self.id
    }

    /// A fresh sensor of this type.
    #[must_use]
    pub fn create(&self) -> Box<dyn Sensor<E>> {
        (self.create)()
    }
}

impl<E: LivingEntity> SensorType<E> {
    /// Vanilla `SensorType.NEAREST_LIVING_ENTITIES`.
    #[must_use]
    pub const fn nearest_living_entities() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_living_entities"),
            NearestLivingEntitySensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.NEAREST_PLAYERS`.
    #[must_use]
    pub const fn nearest_players() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_players"),
            PlayerSensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.HURT_BY`.
    #[must_use]
    pub const fn hurt_by() -> Self {
        Self::new(
            Identifier::vanilla_static("hurt_by"),
            HurtBySensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.IS_IN_WATER`.
    #[must_use]
    pub const fn is_in_water() -> Self {
        Self::new(
            Identifier::vanilla_static("is_in_water"),
            IsInWaterSensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.NEAREST_ADULT`.
    #[must_use]
    pub const fn nearest_adult() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_adult"),
            AdultSensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.NEAREST_ADULT_ANY_TYPE`.
    #[must_use]
    pub const fn nearest_adult_any_type() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_adult_any_type"),
            AdultSensorAnyType::create::<E>,
        )
    }

    /// Vanilla `SensorType.AXOLOTL_ATTACKABLES`.
    #[must_use]
    pub const fn axolotl_attackables() -> Self {
        Self::new(
            Identifier::vanilla_static("axolotl_attackables"),
            AxolotlAttackablesSensor::create::<E>,
        )
    }

    /// Vanilla `SensorType.FROG_ATTACKABLES`.
    #[must_use]
    pub const fn frog_attackables() -> Self {
        Self::new(
            Identifier::vanilla_static("frog_attackables"),
            FrogAttackablesSensor::create::<E>,
        )
    }
}

impl<E: Mob> SensorType<E> {
    /// Vanilla `SensorType.NEAREST_ITEMS`.
    #[must_use]
    pub const fn nearest_items() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_items"),
            NearestItemSensor::create::<E>,
        )
    }
}

impl<E: PathfinderMob> SensorType<E> {
    /// Vanilla `SensorType.FROG_TEMPTATIONS`.
    #[must_use]
    pub const fn frog_temptations() -> Self {
        Self::new(
            Identifier::vanilla_static("frog_temptations"),
            frog_temptations::<E>,
        )
    }

    /// Vanilla `SensorType.NAUTILUS_TEMPTATIONS`.
    #[must_use]
    pub const fn nautilus_temptations() -> Self {
        Self::new(
            Identifier::vanilla_static("nautilus_temptations"),
            nautilus_temptations::<E>,
        )
    }

    /// Vanilla `SensorType.FOOD_TEMPTATIONS`.
    #[must_use]
    pub const fn food_temptations() -> Self {
        Self::new(
            Identifier::vanilla_static("food_temptations"),
            food_temptations::<E>,
        )
    }
}

/// A sensor and its countdown to the next scan.
pub(super) struct SensorTicker<E: ?Sized> {
    sensor: Box<dyn Sensor<E>>,
    scan_rate: i32,
    time_to_tick: i64,
}

impl<E: ?Sized> SensorTicker<E> {
    /// Delays the first scan by a random `0..scan_rate` ticks, spreading sensors of
    /// mobs spawned together (vanilla `Sensor.randomlyDelayStart`).
    pub(super) fn randomly_delayed(sensor: Box<dyn Sensor<E>>) -> Self {
        let scan_rate = sensor.scan_rate();
        let start_delay = rand::random_range(0..scan_rate);
        Self::with_start_delay(sensor, start_delay)
    }

    pub(super) fn with_start_delay(sensor: Box<dyn Sensor<E>>, start_delay: i32) -> Self {
        Self {
            scan_rate: sensor.scan_rate(),
            sensor,
            time_to_tick: i64::from(start_delay),
        }
    }

    pub(super) fn requires(&self) -> Vec<MemoryKey> {
        self.sensor.requires()
    }

    pub(super) fn tick(&mut self, world: &Arc<World>, body: &E) {
        self.time_to_tick -= 1;
        if self.time_to_tick <= 0 {
            self.time_to_tick = i64::from(self.scan_rate);
            self.sensor.do_tick(world, body);
        }
    }
}

fn follow_range(body: &dyn LivingEntity) -> f64 {
    body.attributes()
        .lock()
        .required_value(vanilla_attributes::FOLLOW_RANGE)
}

fn targets_attack_target(body: &dyn LivingEntity, target: &dyn LivingEntity) -> bool {
    body.living_base()
        .brain()
        .is_memory_value(&memory::ATTACK_TARGET, |attack_target| {
            attack_target.is(target)
        })
}

/// Whether `body` notices `target` (vanilla `Sensor.isEntityTargetable`). Its current
/// attack target stays noticed while invisible.
pub fn is_entity_targetable(
    world: &World,
    body: &dyn LivingEntity,
    target: &dyn LivingEntity,
) -> bool {
    let conditions = TargetingConditions::for_non_combat().range(follow_range(body));
    let conditions = if targets_attack_target(body, target) {
        conditions.ignore_invisibility_testing()
    } else {
        conditions
    };
    conditions.test(world, Some(body), target)
}

/// Whether `body` may attack `target` (vanilla `Sensor.isEntityAttackable`). Its current
/// attack target stays attackable while invisible.
pub fn is_entity_attackable(
    world: &World,
    body: &dyn LivingEntity,
    target: &dyn LivingEntity,
) -> bool {
    let conditions = TargetingConditions::for_combat().range(follow_range(body));
    let conditions = if targets_attack_target(body, target) {
        conditions.ignore_invisibility_testing()
    } else {
        conditions
    };
    conditions.test(world, Some(body), target)
}

/// Like [`is_entity_attackable`], ignoring line of sight (vanilla
/// `Sensor.isEntityAttackableIgnoringLineOfSight`).
pub fn is_entity_attackable_ignoring_line_of_sight(
    world: &World,
    body: &dyn LivingEntity,
    target: &dyn LivingEntity,
) -> bool {
    let conditions = TargetingConditions::for_combat()
        .range(follow_range(body))
        .ignore_line_of_sight();
    let conditions = if targets_attack_target(body, target) {
        conditions.ignore_invisibility_testing()
    } else {
        conditions
    };
    conditions.test(world, Some(body), target)
}
