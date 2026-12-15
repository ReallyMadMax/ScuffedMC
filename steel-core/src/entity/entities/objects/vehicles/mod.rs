//! Vehicle entity implementations.

mod abstract_minecart;
mod boat;
mod chest_minecart;
mod chest_vehicle;
mod minecart;
mod minecart_behavior;
mod spawner_minecart;
mod tnt_minecart;
mod vehicle_entity;

pub use abstract_minecart::{AbstractMinecart, AbstractMinecartBase};
pub(crate) use abstract_minecart::{CreateMinecartError, create_minecart, rail_exits};
pub use boat::{
    AbstractBoat, AbstractBoatBase, BoatEntity, BoatStatus, ChestBoatEntity, ChestRaftEntity,
    RaftEntity,
};
pub use chest_minecart::ChestMinecartEntity;
pub use chest_vehicle::{CHEST_VEHICLE_SLOTS, ChestVehicleStorage};
pub use minecart::MinecartEntity;
pub use minecart_behavior::MinecartBehavior;
pub use spawner_minecart::SpawnerMinecartEntity;
pub use tnt_minecart::TntMinecartEntity;
pub use vehicle_entity::VehicleEntity;

#[cfg(test)]
#[path = "tests/support.rs"]
mod test_support;
