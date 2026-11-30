//! Vanilla sculk: the charge spreader, the `SculkBehaviour` capability, the sculk blocks that
//! consume charge or produce it, and the vibration-hearing sensors and shriekers it grows.
//!
//! `SculkVeinBlock` stays with the other multiface blocks in `vegetation`.

mod behaviour;
mod calibrated_sculk_sensor_block;
mod sculk_block;
mod sculk_catalyst_block;
mod sculk_sensor_block;
mod sculk_shrieker_block;
mod spreader;

pub use behaviour::{DefaultSculkBehaviour, SculkBehaviour, SculkRandom, SculkSpreadLevel};
pub use calibrated_sculk_sensor_block::CalibratedSculkSensorBlock;
pub use sculk_block::SculkBlock;
pub use sculk_catalyst_block::SculkCatalystBlock;
pub use sculk_sensor_block::SculkSensorBlock;
pub use sculk_shrieker_block::SculkShriekerBlock;
pub use spreader::{ChargeCursor, SculkSpreader};
