//! Vanilla `VibrationSelector`.

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::nbt::NbtNumeric as _;

use super::{VibrationInfo, get_game_event_frequency};

const EVENT_KEY: &str = "event";
const TICK_KEY: &str = "tick";
/// Tick saved while no candidate is held.
const NO_CANDIDATE_TICK: i64 = -1;

/// Keeps the best vibration heard during one game tick.
///
/// Within a tick the closest vibration wins, and the higher frequency breaks distance ties.
/// The first vibration of a tick blocks every vibration of later ticks until it is chosen.
#[derive(Clone, Default)]
pub struct VibrationSelector {
    current_vibration_data: Option<VibrationEvent>,
}

#[derive(Clone)]
struct VibrationEvent {
    event: VibrationInfo,
    tick: i64,
}

impl VibrationSelector {
    /// Offers a vibration heard at game time `tick_time`.
    pub fn add_candidate(&mut self, new_vibration: VibrationInfo, tick_time: i64) {
        if self.should_replace_vibration(&new_vibration, tick_time) {
            self.current_vibration_data = Some(VibrationEvent {
                event: new_vibration,
                tick: tick_time,
            });
        }
    }

    fn should_replace_vibration(&self, new_vibration: &VibrationInfo, tick_time: i64) -> bool {
        let Some(previous_data) = &self.current_vibration_data else {
            return true;
        };
        if tick_time != previous_data.tick {
            return false;
        }
        let previous_vibration = &previous_data.event;
        if new_vibration.distance() < previous_vibration.distance() {
            return true;
        }
        if new_vibration.distance() > previous_vibration.distance() {
            return false;
        }
        get_game_event_frequency(new_vibration.game_event())
            > get_game_event_frequency(previous_vibration.game_event())
    }

    /// The held vibration, once a game tick after the one it was heard in has begun.
    #[must_use]
    pub fn chosen_candidate(&self, time: i64) -> Option<&VibrationInfo> {
        self.current_vibration_data
            .as_ref()
            .filter(|data| data.tick < time)
            .map(|data| &data.event)
    }

    /// Forgets the held vibration.
    pub fn start_over(&mut self) {
        self.current_vibration_data = None;
    }

    /// Vanilla `VibrationSelector.CODEC` decoding; `None` without the required tick.
    #[must_use]
    pub fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let tick = nbt.get(TICK_KEY)?.codec_i64()?;
        let event = nbt
            .compound(EVENT_KEY)
            .and_then(|event| VibrationInfo::load(&event));
        Some(Self {
            current_vibration_data: event.map(|event| VibrationEvent { event, tick }),
        })
    }

    /// Vanilla `VibrationSelector.CODEC` encoding.
    #[must_use]
    pub fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if let Some(data) = &self.current_vibration_data {
            nbt.insert(EVENT_KEY, NbtTag::Compound(data.event.save()));
        }
        nbt.insert(
            TICK_KEY,
            self.current_vibration_data
                .as_ref()
                .map_or(NO_CANDIDATE_TICK, |data| data.tick),
        );
        nbt
    }
}
