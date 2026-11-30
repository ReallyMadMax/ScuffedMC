//! Vanilla `CopperGolemState` and `CopperGolemOxidationLevels`.

use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_events;

use crate::behavior::blocks::WeatherState;

/// What a copper golem is doing with a container, synced for its animations
/// (vanilla `CopperGolemState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopperGolemState {
    /// Not using a container.
    Idle,
    /// Taking an item out of a container.
    GettingItem,
    /// Reaching into a container with nothing to take.
    GettingNoItem,
    /// Putting its item into a container.
    DroppingItem,
    /// Finding no room for its item in a container.
    DroppingNoItem,
}

impl CopperGolemState {
    const ALL: [Self; 5] = [
        Self::Idle,
        Self::GettingItem,
        Self::GettingNoItem,
        Self::DroppingItem,
        Self::DroppingNoItem,
    ];

    /// The synced id.
    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }

    /// The state with synced id `id`, idle when out of range (vanilla `BY_ID` with
    /// `ZERO`).
    #[must_use]
    pub fn by_id(id: i32) -> Self {
        usize::try_from(id)
            .ok()
            .and_then(|index| Self::ALL.get(index))
            .copied()
            .unwrap_or(Self::Idle)
    }
}

/// The sounds of one oxidation stage (vanilla `CopperGolemOxidationLevel`).
///
/// VANILLA CLIENT-LOCAL: vanilla also keeps the head spin sound, played by the
/// client's idle animation, and the textures.
pub(super) struct OxidationLevel {
    pub(super) hurt_sound: SoundEventRef,
    pub(super) death_sound: SoundEventRef,
    pub(super) step_sound: SoundEventRef,
}

impl OxidationLevel {
    const UNAFFECTED: Self = Self {
        hurt_sound: &sound_events::ENTITY_COPPER_GOLEM_HURT,
        death_sound: &sound_events::ENTITY_COPPER_GOLEM_DEATH,
        step_sound: &sound_events::ENTITY_COPPER_GOLEM_STEP,
    };
    const EXPOSED: Self = Self::UNAFFECTED;
    const WEATHERED: Self = Self {
        hurt_sound: &sound_events::ENTITY_COPPER_GOLEM_WEATHERED_HURT,
        death_sound: &sound_events::ENTITY_COPPER_GOLEM_WEATHERED_DEATH,
        step_sound: &sound_events::ENTITY_COPPER_GOLEM_WEATHERED_STEP,
    };
    const OXIDIZED: Self = Self {
        hurt_sound: &sound_events::ENTITY_COPPER_GOLEM_OXIDIZED_HURT,
        death_sound: &sound_events::ENTITY_COPPER_GOLEM_OXIDIZED_DEATH,
        step_sound: &sound_events::ENTITY_COPPER_GOLEM_OXIDIZED_STEP,
    };

    /// Vanilla `CopperGolemOxidationLevels.getOxidationLevel`.
    pub(super) const fn of(state: WeatherState) -> &'static Self {
        match state {
            WeatherState::Unaffected => &Self::UNAFFECTED,
            WeatherState::Exposed => &Self::EXPOSED,
            WeatherState::Weathered => &Self::WEATHERED,
            WeatherState::Oxidized => &Self::OXIDIZED,
        }
    }
}
