//! Caps a request queue's in-flight requests and its starts per second, as DH clients and
//! DH's own server both do.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Window the start rate is measured over.
const RATE_WINDOW: Duration = Duration::from_secs(1);

/// In-flight and per-second cap for one request queue.
#[derive(Debug)]
pub struct RequestLimiter {
    limit: usize,
    in_flight: usize,
    starts: VecDeque<Instant>,
}

impl RequestLimiter {
    /// A limiter allowing `limit` requests in flight and `limit` starts per second (at least 1).
    #[must_use]
    pub fn new(limit: i32) -> Self {
        Self {
            limit: usize::try_from(limit).unwrap_or_default().max(1),
            in_flight: 0,
            starts: VecDeque::new(),
        }
    }

    /// Starts a request at `now` when both caps allow it.
    pub fn try_acquire(&mut self, now: Instant) -> bool {
        while self
            .starts
            .front()
            .is_some_and(|&start| now.saturating_duration_since(start) > RATE_WINDOW)
        {
            self.starts.pop_front();
        }
        if self.in_flight >= self.limit || self.starts.len() >= self.limit {
            return false;
        }
        self.in_flight += 1;
        self.starts.push_back(now);
        true
    }

    /// Ends a request started by [`Self::try_acquire`].
    pub const fn release(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::RequestLimiter;

    #[test]
    fn limiter_caps_in_flight_and_rate() {
        let start = Instant::now();
        let mut limiter = RequestLimiter::new(2);

        assert!(limiter.try_acquire(start));
        assert!(limiter.try_acquire(start));
        assert!(!limiter.try_acquire(start), "two in flight");

        limiter.release();
        assert!(
            !limiter.try_acquire(start + Duration::from_millis(500)),
            "two starts within the last second"
        );
        assert!(limiter.try_acquire(start + Duration::from_millis(1_001)));
    }

    #[test]
    fn non_positive_limit_still_allows_one() {
        let mut limiter = RequestLimiter::new(0);

        assert!(limiter.try_acquire(Instant::now()));
    }

    #[test]
    fn release_without_acquire_does_not_underflow() {
        let mut limiter = RequestLimiter::new(1);
        limiter.release();

        assert!(limiter.try_acquire(Instant::now()));
        assert!(!limiter.try_acquire(Instant::now()));
    }
}
