//! Wall-clock modification times for chunks.

use std::time::{SystemTime, UNIX_EPOCH};

/// Stored when a chunk's last-modified time is unknown.
pub(crate) const UNKNOWN_LAST_MODIFIED_MS: u64 = 0;

/// Returns the current Unix time in milliseconds, or the unknown marker if the system clock
/// is before the Unix epoch.
#[must_use]
pub fn unix_millis_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(UNKNOWN_LAST_MODIFIED_MS, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
