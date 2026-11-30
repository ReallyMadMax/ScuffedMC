//! Vanilla `VibrationSystem.Data`.

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::nbt::NbtNumeric as _;

use super::{VibrationInfo, VibrationSelector};

const EVENT_KEY: &str = "event";
const SELECTOR_KEY: &str = "selector";
const EVENT_DELAY_KEY: &str = "event_delay";

/// The vibration on its way to a listener and the candidates for the next one.
#[derive(Clone, Default)]
pub struct VibrationData {
    current_vibration: Option<VibrationInfo>,
    travel_time_in_ticks: i32,
    selection_strategy: VibrationSelector,
    reload_vibration_particle: bool,
}

impl VibrationData {
    /// The key block entities save their vibration data under.
    pub const NBT_TAG_KEY: &'static str = "listener";

    /// The candidates for the next vibration.
    #[must_use]
    pub const fn selection_strategy(&self) -> &VibrationSelector {
        &self.selection_strategy
    }

    /// The candidates for the next vibration.
    pub const fn selection_strategy_mut(&mut self) -> &mut VibrationSelector {
        &mut self.selection_strategy
    }

    /// The vibration traveling to the listener.
    #[must_use]
    pub const fn current_vibration(&self) -> Option<&VibrationInfo> {
        self.current_vibration.as_ref()
    }

    /// Sets the vibration traveling to the listener.
    pub fn set_current_vibration(&mut self, current_vibration: Option<VibrationInfo>) {
        self.current_vibration = current_vibration;
    }

    /// Ticks left until the current vibration arrives.
    #[must_use]
    pub const fn travel_time_in_ticks(&self) -> i32 {
        self.travel_time_in_ticks
    }

    /// Sets the ticks left until the current vibration arrives.
    pub const fn set_travel_time_in_ticks(&mut self, travel_time_in_ticks: i32) {
        self.travel_time_in_ticks = travel_time_in_ticks;
    }

    /// Advances the current vibration by one tick.
    pub fn decrement_travel_time(&mut self) {
        self.travel_time_in_ticks = 0.max(self.travel_time_in_ticks - 1);
    }

    /// Whether the traveling vibration's particle must be resent, as after loading.
    #[must_use]
    pub const fn should_reload_vibration_particle(&self) -> bool {
        self.reload_vibration_particle
    }

    /// Sets whether the traveling vibration's particle must be resent.
    pub const fn set_reload_vibration_particle(&mut self, reload_vibration_particle: bool) {
        self.reload_vibration_particle = reload_vibration_particle;
    }

    /// Vanilla `VibrationSystem.Data.CODEC` decoding; `None` when the selector is missing or
    /// a field is invalid. Loaded data resends the particle of its traveling vibration.
    #[must_use]
    pub fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let current_vibration = nbt
            .compound(EVENT_KEY)
            .and_then(|event| VibrationInfo::load(&event));
        let selection_strategy = VibrationSelector::load(&nbt.compound(SELECTOR_KEY)?)?;
        let travel_time_in_ticks = match nbt.get(EVENT_DELAY_KEY) {
            Some(tag) => tag.codec_i32().filter(|delay| *delay >= 0)?,
            None => 0,
        };
        Some(Self {
            current_vibration,
            travel_time_in_ticks,
            selection_strategy,
            reload_vibration_particle: true,
        })
    }

    /// Vanilla `VibrationSystem.Data.CODEC` encoding.
    #[must_use]
    pub fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if let Some(event) = &self.current_vibration {
            nbt.insert(EVENT_KEY, NbtTag::Compound(event.save()));
        }
        nbt.insert(
            SELECTOR_KEY,
            NbtTag::Compound(self.selection_strategy.save()),
        );
        nbt.insert(EVENT_DELAY_KEY, self.travel_time_in_ticks);
        nbt
    }
}
