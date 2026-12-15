//! Vanilla `Boat`, `Raft`, `ChestBoat` and `ChestRaft`: boats and rafts, with or without
//! a chest.

use std::sync::Weak;

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::items::ItemRef;
use steel_registry::vanilla_entity_data::AbstractBoatEntityData;
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use super::super::chest_vehicle::ChestVehicleStorage;
use super::glue::abstract_boat_entity;
use super::{AbstractBoat, AbstractBoatBase};
use crate::entity::{Entity as _, EntityBase, EntityBaseLoad};
use crate::world::World;

/// Vanilla `Boat.rideHeight`: the boat's height over `3.0F`.
const BOAT_RIDE_HEIGHT_DIVISOR: f32 = 3.0;
/// Vanilla `Raft.rideHeight`: `0.8888889F` of the raft's height.
const RAFT_RIDE_HEIGHT_FRACTION: f32 = 0.888_888_9;
/// Vanilla `AbstractChestBoat.getSinglePassengerXOffset`: the rider sits ahead of the chest.
const CHEST_BOAT_RIDER_OFFSET: f32 = 0.15;

/// A wooden boat.
#[entity_behavior(class = "Boat")]
pub struct BoatEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<AbstractBoatEntityData>,
    boat_base: AbstractBoatBase,
    #[json_arg(vanilla_items, json = "drop_item")]
    drop_item: ItemRef,
}

/// A bamboo raft.
#[entity_behavior(class = "Raft")]
pub struct RaftEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<AbstractBoatEntityData>,
    boat_base: AbstractBoatBase,
    #[json_arg(vanilla_items, json = "drop_item")]
    drop_item: ItemRef,
}

/// A wooden boat with a chest.
#[entity_behavior(class = "ChestBoat")]
pub struct ChestBoatEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<AbstractBoatEntityData>,
    boat_base: AbstractBoatBase,
    chest: ChestVehicleStorage,
    #[json_arg(vanilla_items, json = "drop_item")]
    drop_item: ItemRef,
}

/// A bamboo raft with a chest.
#[entity_behavior(class = "ChestRaft")]
pub struct ChestRaftEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<AbstractBoatEntityData>,
    boat_base: AbstractBoatBase,
    chest: ChestVehicleStorage,
    #[json_arg(vanilla_items, json = "drop_item")]
    drop_item: ItemRef,
}

macro_rules! boat_constructors {
    ($name:ident, $key:literal $(, $chest:ident)?) => {
        // SAFETY: This key is owned by Steel and uniquely identifies this boat struct.
        unsafe impl DowncastType for $name {
            const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new($key);
        }

        impl $name {
            /// Creates a boat that drops `drop_item` when destroyed.
            #[must_use]
            pub fn new(
                entity_type: EntityTypeRef,
                id: i32,
                position: DVec3,
                world: Weak<World>,
                drop_item: ItemRef,
            ) -> Self {
                Self {
                    base: EntityBase::new(id, position, entity_type.dimensions, world),
                    entity_type,
                    entity_data: SyncMutex::new(AbstractBoatEntityData::new()),
                    boat_base: AbstractBoatBase::new(),
                    $($chest: ChestVehicleStorage::new(),)?
                    drop_item,
                }
            }

            /// Creates a boat from saved data.
            #[must_use]
            pub fn from_saved(
                entity_type: EntityTypeRef,
                load: EntityBaseLoad,
                drop_item: ItemRef,
            ) -> Self {
                Self {
                    base: EntityBase::from_load(load, entity_type.dimensions),
                    entity_type,
                    entity_data: SyncMutex::new(AbstractBoatEntityData::new()),
                    boat_base: AbstractBoatBase::new(),
                    $($chest: ChestVehicleStorage::new(),)?
                    drop_item,
                }
            }
        }

        abstract_boat_entity!($($chest)? $name);
    };
}

boat_constructors!(BoatEntity, "steel:entity/boat");
boat_constructors!(RaftEntity, "steel:entity/raft");
boat_constructors!(ChestBoatEntity, "steel:entity/chest_boat", chest);
boat_constructors!(ChestRaftEntity, "steel:entity/chest_raft", chest);

impl AbstractBoat for BoatEntity {
    fn boat_base(&self) -> &AbstractBoatBase {
        &self.boat_base
    }

    fn boat_data(&self) -> &SyncMutex<AbstractBoatEntityData> {
        &self.entity_data
    }

    fn ride_height(&self) -> f64 {
        f64::from(self.base().dimensions().height / BOAT_RIDE_HEIGHT_DIVISOR)
    }
}

impl AbstractBoat for RaftEntity {
    fn boat_base(&self) -> &AbstractBoatBase {
        &self.boat_base
    }

    fn boat_data(&self) -> &SyncMutex<AbstractBoatEntityData> {
        &self.entity_data
    }

    fn ride_height(&self) -> f64 {
        f64::from(self.base().dimensions().height * RAFT_RIDE_HEIGHT_FRACTION)
    }
}

impl AbstractBoat for ChestBoatEntity {
    fn boat_base(&self) -> &AbstractBoatBase {
        &self.boat_base
    }

    fn boat_data(&self) -> &SyncMutex<AbstractBoatEntityData> {
        &self.entity_data
    }

    fn ride_height(&self) -> f64 {
        f64::from(self.base().dimensions().height / BOAT_RIDE_HEIGHT_DIVISOR)
    }

    fn single_passenger_x_offset(&self) -> f32 {
        CHEST_BOAT_RIDER_OFFSET
    }

    fn max_passengers(&self) -> usize {
        1
    }
}

impl AbstractBoat for ChestRaftEntity {
    fn boat_base(&self) -> &AbstractBoatBase {
        &self.boat_base
    }

    fn boat_data(&self) -> &SyncMutex<AbstractBoatEntityData> {
        &self.entity_data
    }

    fn ride_height(&self) -> f64 {
        f64::from(self.base().dimensions().height * RAFT_RIDE_HEIGHT_FRACTION)
    }

    fn single_passenger_x_offset(&self) -> f32 {
        CHEST_BOAT_RIDER_OFFSET
    }

    fn max_passengers(&self) -> usize {
        1
    }
}

impl ChestBoatEntity {
    /// The boat's chest.
    #[must_use]
    pub const fn chest(&self) -> &ChestVehicleStorage {
        &self.chest
    }
}

impl ChestRaftEntity {
    /// The raft's chest.
    #[must_use]
    pub const fn chest(&self) -> &ChestVehicleStorage {
        &self.chest
    }
}
