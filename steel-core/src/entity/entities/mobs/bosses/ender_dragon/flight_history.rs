//! Vanilla `DragonFlightHistory`: the dragon's recent heights and headings, which its
//! neck and tail trail behind.

/// Vanilla `LENGTH`.
const LENGTH: usize = 64;
/// Vanilla `MASK`.
const MASK: i32 = 63;

/// Vanilla `DragonFlightHistory.Sample`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FlightSample {
    /// The dragon's Y.
    pub y: f64,
    /// The dragon's yaw.
    pub y_rot: f32,
}

/// Vanilla `DragonFlightHistory`: a ring of the last 64 samples.
#[derive(Debug, Clone)]
pub struct DragonFlightHistory {
    samples: [FlightSample; LENGTH],
    head: i32,
}

impl Default for DragonFlightHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl DragonFlightHistory {
    /// An empty history; the first sample fills every slot.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            samples: [FlightSample { y: 0.0, y_rot: 0.0 }; LENGTH],
            head: -1,
        }
    }

    /// Vanilla `record`.
    pub const fn record(&mut self, y: f64, y_rot: f32) {
        let sample = FlightSample { y, y_rot };
        if self.head < 0 {
            self.samples = [sample; LENGTH];
        }
        self.head += 1;
        if self.head == LENGTH as i32 {
            self.head = 0;
        }
        self.samples[self.head as usize] = sample;
    }

    /// Vanilla `get(delay)`: the sample `delay` ticks back.
    #[must_use]
    pub const fn get(&self, delay: i32) -> FlightSample {
        self.samples[((self.head - delay) & MASK) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::DragonFlightHistory;

    #[test]
    fn the_first_sample_fills_the_history() {
        let mut history = DragonFlightHistory::new();
        history.record(70.0, 15.0);

        assert!((history.get(0).y - 70.0).abs() < f64::EPSILON);
        assert!((history.get(63).y - 70.0).abs() < f64::EPSILON);
    }

    #[test]
    fn later_samples_are_read_back_by_delay() {
        let mut history = DragonFlightHistory::new();
        for tick in 0..70 {
            history.record(f64::from(tick), tick as f32);
        }

        assert!((history.get(0).y - 69.0).abs() < f64::EPSILON);
        assert!((history.get(5).y - 64.0).abs() < f64::EPSILON);
        assert!((history.get(10).y_rot - 59.0).abs() < f32::EPSILON);
    }
}
