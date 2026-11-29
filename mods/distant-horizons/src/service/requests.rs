//! Request checks (spec §7.6) and change classification.

use std::time::Instant;

use steel_utils::{ChunkPos, Identifier};

use crate::config::DhConfig;
use crate::lod::SectionPos;
use crate::lod::section_pos::{CHUNKS_PER_SECTION, CHUNKS_PER_SECTION_SIDE};
use crate::protocol::messages::DhExceptionKind;
use crate::session::DhSession;

/// The fields of a data-source request the checks read.
pub struct RequestView<'a> {
    /// Level key the client named.
    pub level_name: &'a str,
    /// Requested section.
    pub section: SectionPos,
    /// The client's copy's time; present for sync requests.
    pub client_timestamp_ms: Option<i64>,
}

/// Chebyshev distance in chunks from `chunk` to the nearest chunk of a detail-6 `section`.
pub(crate) fn chunk_distance_to_section(chunk: ChunkPos, section: SectionPos) -> i64 {
    let axis = |position: i32, section_coordinate: i32| {
        let low = i64::from(section_coordinate) * i64::from(CHUNKS_PER_SECTION_SIDE);
        let high = low + i64::from(CHUNKS_PER_SECTION_SIDE) - 1;
        let position = i64::from(position);
        if position < low {
            low - position
        } else if position > high {
            position - high
        } else {
            0
        }
    };
    axis(chunk.0.x, section.x).max(axis(chunk.0.y, section.z))
}

/// Applies the request table's checks in order: readiness and level, detail level, bounds and
/// distance, then the rate limit (which starts the request on success).
///
/// # Errors
/// Returns the exception the client is sent instead of data.
pub fn precheck(
    session: &mut DhSession,
    request: &RequestView<'_>,
    player_world: &Identifier,
    player_chunk: ChunkPos,
    config: &DhConfig,
    now: Instant,
) -> Result<(), DhExceptionKind> {
    let Some(merged) = session.merged.filter(|_| session.is_ready()) else {
        return Err(DhExceptionKind::RequestRejected);
    };
    if session.level_keys.get(request.level_name) != Some(player_world) {
        return Err(DhExceptionKind::RequestRejected);
    }
    let is_sync = request.client_timestamp_ms.is_some();
    if is_sync && !merged.sync_on_load_enabled {
        return Err(DhExceptionKind::RequestRejected);
    }
    if request.section.detail != SectionPos::BLOCK_DETAIL_LEVEL {
        return Err(DhExceptionKind::SectionRequiresSplitting);
    }
    let bounds = config.bounds;
    if bounds.radius > 0 {
        let center = ChunkPos::new(bounds.center_x, bounds.center_z);
        if chunk_distance_to_section(center, request.section) > i64::from(bounds.radius) {
            return Err(DhExceptionKind::RequestOutOfRange);
        }
    }
    let max_distance = if is_sync {
        merged.max_sync_on_load_request_distance
    } else {
        merged.max_generation_request_distance
    };
    if chunk_distance_to_section(player_chunk, request.section) > i64::from(max_distance) {
        return Err(DhExceptionKind::RequestOutOfRange);
    }
    let limiter = if is_sync {
        &mut session.sync_limiter
    } else {
        &mut session.fetch_limiter
    };
    if limiter.try_acquire(now) {
        Ok(())
    } else {
        Err(DhExceptionKind::RateLimited)
    }
}

/// What a request's section needs, from its chunks' last-modified times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classified {
    /// No chunk of the section is stored at Full.
    Missing,
    /// The client's copy is current.
    Unchanged,
    /// Build and send the section.
    Build {
        /// Newest last-modified time of the present chunks.
        last_modified_ms: u64,
    },
}

/// Classifies a section from its chunks' times (`None` = chunk missing) and the client's copy's
/// time (present for sync requests).
#[must_use]
pub fn classify(
    times: &[Option<u64>; CHUNKS_PER_SECTION],
    client_timestamp_ms: Option<i64>,
) -> Classified {
    let Some(newest) = times.iter().flatten().copied().max() else {
        return Classified::Missing;
    };
    let unchanged = client_timestamp_ms
        .and_then(|timestamp| u64::try_from(timestamp).ok())
        .is_some_and(|timestamp| timestamp >= newest);
    if unchanged {
        Classified::Unchanged
    } else {
        Classified::Build {
            last_modified_ms: newest,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;
    use std::time::Instant;

    use steel_utils::{ChunkPos, Identifier};

    use super::{Classified, RequestView, classify, precheck};
    use crate::config::{BoundsConfig, DhConfig};
    use crate::lod::SectionPos;
    use crate::protocol::messages::DhExceptionKind;
    use crate::protocol::session_config::SessionConfig;
    use crate::session::DhSession;
    use crate::session::limiter::RequestLimiter;

    const LEVEL_KEY: &str = "seed@minecraft:overworld";

    fn overworld() -> Identifier {
        Identifier::vanilla_static("overworld")
    }

    fn ready_session(config: &DhConfig) -> DhSession {
        let mut session = DhSession::new(Weak::new());
        let merged = SessionConfig::from_config(config);
        session.fetch_limiter = RequestLimiter::new(merged.generation_request_rate_limit);
        session.sync_limiter = RequestLimiter::new(merged.sync_on_load_rate_limit);
        session.merged = Some(merged);
        session.level_keys.insert(LEVEL_KEY.to_owned(), overworld());
        session
    }

    fn request(detail: u8, x: i32, z: i32) -> RequestView<'static> {
        RequestView {
            level_name: LEVEL_KEY,
            section: SectionPos { detail, x, z },
            client_timestamp_ms: None,
        }
    }

    fn check(
        session: &mut DhSession,
        request: &RequestView<'_>,
        world: &Identifier,
        config: &DhConfig,
    ) -> Result<(), DhExceptionKind> {
        precheck(
            session,
            request,
            world,
            ChunkPos::new(0, 0),
            config,
            Instant::now(),
        )
    }

    #[test]
    fn precheck_order_matches_spec_table() {
        let config = DhConfig::default();
        let world = overworld();

        let mut not_ready = DhSession::new(Weak::new());
        assert_eq!(
            check(&mut not_ready, &request(6, 0, 0), &world, &config),
            Err(DhExceptionKind::RequestRejected)
        );

        let mut session = ready_session(&config);
        let unknown_level = RequestView {
            level_name: "other",
            ..request(6, 0, 0)
        };
        assert_eq!(
            check(&mut session, &unknown_level, &world, &config),
            Err(DhExceptionKind::RequestRejected)
        );
        assert_eq!(
            check(&mut session, &request(7, 1_000_000, 0), &world, &config),
            Err(DhExceptionKind::SectionRequiresSplitting),
            "detail is checked before distance"
        );
        assert_eq!(
            check(&mut session, &request(6, 2_000, 0), &world, &config),
            Err(DhExceptionKind::RequestOutOfRange)
        );
        assert_eq!(
            check(&mut session, &request(6, 0, 0), &world, &config),
            Ok(())
        );
    }

    #[test]
    fn rate_limit_is_last() {
        let config = DhConfig {
            request_rate_limit: 1,
            ..DhConfig::default()
        };
        let mut session = ready_session(&config);
        let world = overworld();

        assert_eq!(
            check(&mut session, &request(6, 0, 0), &world, &config),
            Ok(())
        );
        assert_eq!(
            check(&mut session, &request(6, 0, 0), &world, &config),
            Err(DhExceptionKind::RateLimited)
        );
    }

    #[test]
    fn request_for_left_level_is_rejected() {
        let config = DhConfig::default();
        let mut session = ready_session(&config);

        assert_eq!(
            check(
                &mut session,
                &request(6, 0, 0),
                &Identifier::vanilla_static("the_nether"),
                &config
            ),
            Err(DhExceptionKind::RequestRejected)
        );
    }

    #[test]
    fn bounds_limit_requests_unless_radius_is_zero() {
        let unbounded = DhConfig::default();
        let bounded = DhConfig {
            bounds: BoundsConfig {
                center_x: 0,
                center_z: 0,
                radius: 8,
            },
            ..DhConfig::default()
        };
        let world = overworld();

        let mut session = ready_session(&unbounded);
        assert_eq!(
            check(&mut session, &request(6, 100, 0), &world, &unbounded),
            Ok(())
        );
        let mut session = ready_session(&bounded);
        assert_eq!(
            check(&mut session, &request(6, 2, 0), &world, &bounded),
            Ok(())
        );
        assert_eq!(
            check(&mut session, &request(6, 3, 0), &world, &bounded),
            Err(DhExceptionKind::RequestOutOfRange),
            "section 3 starts at chunk 12, beyond radius 8"
        );
    }

    #[test]
    fn sync_request_is_rejected_when_sync_is_disabled() {
        let mut config = DhConfig::default();
        config.sync_on_load.enabled = false;
        let mut session = ready_session(&config);
        let sync = RequestView {
            client_timestamp_ms: Some(1),
            ..request(6, 0, 0)
        };

        assert_eq!(
            check(&mut session, &sync, &overworld(), &config),
            Err(DhExceptionKind::RequestRejected)
        );
    }

    #[test]
    fn classify_all_missing_is_missing() {
        assert_eq!(classify(&[None; 16], None), Classified::Missing);
    }

    #[test]
    fn classify_sync_unchanged_when_ts_not_older() {
        let mut times = [None; 16];
        times[3] = Some(500);
        times[9] = Some(700);

        assert_eq!(classify(&times, Some(700)), Classified::Unchanged);
        assert_eq!(
            classify(&times, Some(699)),
            Classified::Build {
                last_modified_ms: 700
            }
        );
    }

    #[test]
    fn classify_fetch_always_builds() {
        let mut times = [None; 16];
        times[0] = Some(1);

        assert_eq!(
            classify(&times, None),
            Classified::Build {
                last_modified_ms: 1
            }
        );
    }

    #[test]
    fn classify_negative_client_time_builds() {
        let mut times = [None; 16];
        times[0] = Some(1);

        assert_eq!(
            classify(&times, Some(-5)),
            Classified::Build {
                last_modified_ms: 1
            }
        );
    }
}
