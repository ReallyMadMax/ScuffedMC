//! Golems: constructed mobs that never despawn (vanilla `AbstractGolem` subclasses).

mod copper_golem;
mod iron_golem;
mod snow_golem;

pub use copper_golem::{CopperGolemAi, CopperGolemEntity, CopperGolemState};
pub use iron_golem::IronGolemEntity;
pub(crate) use iron_golem::OFFER_FLOWER_TICKS;
pub use snow_golem::SnowGolemEntity;

/// Vanilla `AbstractGolem.getAmbientSoundInterval`, in ticks.
const GOLEM_AMBIENT_SOUND_INTERVAL: i32 = 120;
