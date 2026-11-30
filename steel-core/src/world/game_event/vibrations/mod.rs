//! Vanilla `VibrationSystem`: game events heard as vibrations that travel to a listener.
//!
//! A [`VibrationSystem`] owns its [`VibrationData`] and [`VibrationUser`]. Its
//! [`VibrationListener`] picks one candidate per game tick with the [`VibrationSelector`], and
//! [`ticker::tick`] sends it on its way and delivers it once its travel time has elapsed.

mod data;
mod info;
mod listener;
mod selector;
pub mod ticker;
mod user;

#[cfg(test)]
mod tests;

use std::ptr;

use steel_registry::game_events::GameEventRef;
use steel_registry::vanilla_game_events;
use steel_utils::locks::SyncMutex;

pub use data::VibrationData;
pub use info::VibrationInfo;
pub use listener::VibrationListener;
pub use selector::VibrationSelector;
pub use user::VibrationUser;

use crate::behavior::blocks::MAX_REDSTONE_SIGNAL;

/// Frequency of game events that do not vibrate.
pub const NO_VIBRATION_FREQUENCY: i32 = 0;
/// Weakest signal a received vibration emits, however far it traveled.
const MIN_VIBRATION_SIGNAL: i32 = 1;

/// The resonance event of each frequency, starting with frequency 1.
pub static RESONANCE_EVENTS: [GameEventRef; 15] = [
    &vanilla_game_events::RESONATE_1,
    &vanilla_game_events::RESONATE_2,
    &vanilla_game_events::RESONATE_3,
    &vanilla_game_events::RESONATE_4,
    &vanilla_game_events::RESONATE_5,
    &vanilla_game_events::RESONATE_6,
    &vanilla_game_events::RESONATE_7,
    &vanilla_game_events::RESONATE_8,
    &vanilla_game_events::RESONATE_9,
    &vanilla_game_events::RESONATE_10,
    &vanilla_game_events::RESONATE_11,
    &vanilla_game_events::RESONATE_12,
    &vanilla_game_events::RESONATE_13,
    &vanilla_game_events::RESONATE_14,
    &vanilla_game_events::RESONATE_15,
];

/// Vanilla `VIBRATION_FREQUENCY_FOR_EVENT`, without the resonance events, which vibrate at
/// their own frequency.
static VIBRATION_FREQUENCY_FOR_EVENT: &[(GameEventRef, i32)] = &[
    (&vanilla_game_events::STEP, 1),
    (&vanilla_game_events::SWIM, 1),
    (&vanilla_game_events::FLAP, 1),
    (&vanilla_game_events::PROJECTILE_LAND, 2),
    (&vanilla_game_events::HIT_GROUND, 2),
    (&vanilla_game_events::SPLASH, 2),
    (&vanilla_game_events::BOUNCE, 2),
    (&vanilla_game_events::ITEM_INTERACT_FINISH, 3),
    (&vanilla_game_events::PROJECTILE_SHOOT, 3),
    (&vanilla_game_events::INSTRUMENT_PLAY, 3),
    (&vanilla_game_events::ENTITY_ACTION, 4),
    (&vanilla_game_events::ELYTRA_GLIDE, 4),
    (&vanilla_game_events::UNEQUIP, 4),
    (&vanilla_game_events::ENTITY_DISMOUNT, 5),
    (&vanilla_game_events::EQUIP, 5),
    (&vanilla_game_events::ENTITY_INTERACT, 6),
    (&vanilla_game_events::SHEAR, 6),
    (&vanilla_game_events::ENTITY_MOUNT, 6),
    (&vanilla_game_events::ENTITY_DAMAGE, 7),
    (&vanilla_game_events::DRINK, 8),
    (&vanilla_game_events::EAT, 8),
    (&vanilla_game_events::CONTAINER_CLOSE, 9),
    (&vanilla_game_events::BLOCK_CLOSE, 9),
    (&vanilla_game_events::BLOCK_DEACTIVATE, 9),
    (&vanilla_game_events::BLOCK_DETACH, 9),
    (&vanilla_game_events::CONTAINER_OPEN, 10),
    (&vanilla_game_events::BLOCK_OPEN, 10),
    (&vanilla_game_events::BLOCK_ACTIVATE, 10),
    (&vanilla_game_events::BLOCK_ATTACH, 10),
    (&vanilla_game_events::PRIME_FUSE, 10),
    (&vanilla_game_events::NOTE_BLOCK_PLAY, 10),
    (&vanilla_game_events::BLOCK_CHANGE, 11),
    (&vanilla_game_events::BLOCK_DESTROY, 12),
    (&vanilla_game_events::FLUID_PICKUP, 12),
    (&vanilla_game_events::BLOCK_PLACE, 13),
    (&vanilla_game_events::FLUID_PLACE, 13),
    (&vanilla_game_events::ENTITY_PLACE, 14),
    (&vanilla_game_events::LIGHTNING_STRIKE, 14),
    (&vanilla_game_events::TELEPORT, 14),
    (&vanilla_game_events::ENTITY_DIE, 15),
    (&vanilla_game_events::EXPLODE, 15),
];

/// Vanilla `VibrationSystem`: something that hears vibrations.
///
/// Implementors return the [`VibrationData`] and [`VibrationUser`] that their
/// [`VibrationListener`] and [`ticker::tick`] work on.
pub trait VibrationSystem: Send + Sync {
    /// The vibration state, locked only for short reads and writes.
    fn vibration_data(&self) -> &SyncMutex<VibrationData>;

    /// The owner-specific rules for hearing and receiving vibrations.
    fn vibration_user(&self) -> &dyn VibrationUser;
}

/// Returns the frequency `event` vibrates at, or [`NO_VIBRATION_FREQUENCY`].
#[must_use]
pub fn get_game_event_frequency(event: GameEventRef) -> i32 {
    if let Some(&(_, frequency)) = VIBRATION_FREQUENCY_FOR_EVENT
        .iter()
        .find(|(candidate, _)| ptr::eq(*candidate, event))
    {
        return frequency;
    }
    RESONANCE_EVENTS
        .iter()
        .position(|candidate| ptr::eq(*candidate, event))
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or(NO_VIBRATION_FREQUENCY)
}

/// Returns the resonance event of `vibration_frequency`, if it is a vibrating frequency.
#[must_use]
pub fn get_resonance_event_by_frequency(vibration_frequency: i32) -> Option<GameEventRef> {
    let index = usize::try_from(vibration_frequency.checked_sub(1)?).ok()?;
    RESONANCE_EVENTS.get(index).copied()
}

/// The redstone signal of a vibration received `distance` blocks away by a listener hearing up
/// to `listener_radius` blocks.
#[must_use]
pub fn get_redstone_strength_for_distance(distance: f32, listener_radius: i32) -> i32 {
    let power_scale = f64::from(MAX_REDSTONE_SIGNAL) / f64::from(listener_radius);
    MIN_VIBRATION_SIGNAL
        .max(MAX_REDSTONE_SIGNAL - (power_scale * f64::from(distance)).floor() as i32)
}
