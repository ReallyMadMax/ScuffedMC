//! Boss mob implementations.

pub mod ender_dragon;
pub mod wither;

pub use ender_dragon::{
    DragonFlightHistory, DragonPartKind, DragonPhase, EnderDragonEntity, EnderDragonPartEntity,
    FlightSample,
};
pub use wither::WitherBossEntity;
