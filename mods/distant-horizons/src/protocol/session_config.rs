//! The 12-field session config both sides exchange before any request.
//!
//! Encoded as its 12 values in a fixed order with no count prefix: the plan as a one-byte enum
//! ordinal, integers as big-endian `i32`, booleans as one byte.

use super::codec::{DhDecodeError, DhReader, DhWriter};
use crate::config::DhConfig;

/// DH's world-generation plan. The server never sends `Disabled`: clients then stop
/// requesting LODs they do not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenerationPlan {
    /// Surface LODs first, then full chunks.
    SurfaceThenChunks = 0,
    /// Surface LODs only.
    SurfaceOnly = 1,
    /// Full chunks only.
    ChunksOnly = 2,
    /// No generation requests.
    Disabled = 3,
}

impl GenerationPlan {
    /// Every plan, in ordinal order.
    const ALL: [Self; 4] = [
        Self::SurfaceThenChunks,
        Self::SurfaceOnly,
        Self::ChunksOnly,
        Self::Disabled,
    ];

    const fn generation_enabled(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    const fn chunk_generation(self) -> bool {
        matches!(self, Self::SurfaceThenChunks | Self::ChunksOnly)
    }

    const fn surface_generation(self) -> bool {
        matches!(self, Self::SurfaceThenChunks | Self::SurfaceOnly)
    }

    fn from_ordinal(ordinal: u8) -> Result<Self, DhDecodeError> {
        Self::ALL
            .get(usize::from(ordinal))
            .copied()
            .ok_or(DhDecodeError::InvalidEnum {
                field: "generation plan",
                value: i64::from(ordinal),
            })
    }

    /// DH's merge: disabled wins, otherwise the plan with exactly the shared capabilities,
    /// falling back to the server's plan.
    fn merge(server: Self, client: Self) -> Self {
        if !server.generation_enabled() || !client.generation_enabled() {
            return Self::Disabled;
        }
        let surface = server.surface_generation() && client.surface_generation();
        let chunks = server.chunk_generation() && client.chunk_generation();
        Self::ALL
            .into_iter()
            .find(|plan| {
                plan.generation_enabled()
                    && plan.surface_generation() == surface
                    && plan.chunk_generation() == chunks
            })
            .unwrap_or(server)
    }
}

/// The session config, field order as on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionConfig {
    /// `generation.plan`.
    pub generation_plan: GenerationPlan,
    /// `generation.maxRequestDistance`, in chunks.
    pub max_generation_request_distance: i32,
    /// `generation.bounds.centerChunk.x`.
    pub generation_center_chunk_x: i32,
    /// `generation.bounds.centerChunk.z`.
    pub generation_center_chunk_z: i32,
    /// `generation.bounds.radiusInChunks`; 0 = unbounded.
    pub generation_max_chunk_radius: i32,
    /// `generation.requestRateLimit`, per second.
    pub generation_request_rate_limit: i32,
    /// `realTimeUpdates.enable`.
    pub real_time_updates_enabled: bool,
    /// `realTimeUpdates.playerDistance`, in chunks.
    pub real_time_update_distance: i32,
    /// `syncOnLoad.enable`.
    pub sync_on_load_enabled: bool,
    /// `syncOnLoad.maxRequestDistance`, in chunks.
    pub max_sync_on_load_request_distance: i32,
    /// `syncOnLoad.rateLimit`, per second.
    pub sync_on_load_rate_limit: i32,
    /// `common.playerBandwidthLimit`, in KB/s; 0 = unlimited.
    pub player_bandwidth_limit: i32,
}

impl SessionConfig {
    /// The server's side of the session, from its config.
    #[must_use]
    pub const fn from_config(config: &DhConfig) -> Self {
        Self {
            generation_plan: GenerationPlan::SurfaceThenChunks,
            max_generation_request_distance: config.max_request_distance,
            generation_center_chunk_x: config.bounds.center_x,
            generation_center_chunk_z: config.bounds.center_z,
            generation_max_chunk_radius: config.bounds.radius,
            generation_request_rate_limit: config.request_rate_limit,
            real_time_updates_enabled: config.real_time_updates.enabled,
            real_time_update_distance: config.real_time_updates.player_distance,
            sync_on_load_enabled: config.sync_on_load.enabled,
            max_sync_on_load_request_distance: config.sync_on_load.max_request_distance,
            sync_on_load_rate_limit: config.sync_on_load.rate_limit,
            player_bandwidth_limit: config.player_bandwidth_limit,
        }
    }

    /// Merges the client's values into the server's with DH's per-field rules.
    #[must_use]
    pub fn merge(server: &Self, client: &Self) -> Self {
        Self {
            generation_plan: GenerationPlan::merge(server.generation_plan, client.generation_plan),
            max_generation_request_distance: server
                .max_generation_request_distance
                .min(client.max_generation_request_distance),
            generation_center_chunk_x: server.generation_center_chunk_x,
            generation_center_chunk_z: server.generation_center_chunk_z,
            generation_max_chunk_radius: server.generation_max_chunk_radius,
            generation_request_rate_limit: server
                .generation_request_rate_limit
                .min(client.generation_request_rate_limit),
            real_time_updates_enabled: server.real_time_updates_enabled
                && client.real_time_updates_enabled,
            real_time_update_distance: server
                .real_time_update_distance
                .min(client.real_time_update_distance),
            sync_on_load_enabled: server.sync_on_load_enabled && client.sync_on_load_enabled,
            max_sync_on_load_request_distance: server
                .max_sync_on_load_request_distance
                .min(client.max_sync_on_load_request_distance),
            sync_on_load_rate_limit: server
                .sync_on_load_rate_limit
                .min(client.sync_on_load_rate_limit),
            player_bandwidth_limit: merge_bandwidth(
                server.player_bandwidth_limit,
                client.player_bandwidth_limit,
            ),
        }
    }

    /// Writes the 12 values.
    pub fn encode(&self, writer: &mut DhWriter) {
        writer.write_u8(self.generation_plan as u8);
        writer.write_i32(self.max_generation_request_distance);
        writer.write_i32(self.generation_center_chunk_x);
        writer.write_i32(self.generation_center_chunk_z);
        writer.write_i32(self.generation_max_chunk_radius);
        writer.write_i32(self.generation_request_rate_limit);
        writer.write_bool(self.real_time_updates_enabled);
        writer.write_i32(self.real_time_update_distance);
        writer.write_bool(self.sync_on_load_enabled);
        writer.write_i32(self.max_sync_on_load_request_distance);
        writer.write_i32(self.sync_on_load_rate_limit);
        writer.write_i32(self.player_bandwidth_limit);
    }

    /// Reads the 12 values.
    pub fn decode(reader: &mut DhReader<'_>) -> Result<Self, DhDecodeError> {
        Ok(Self {
            generation_plan: GenerationPlan::from_ordinal(reader.read_u8()?)?,
            max_generation_request_distance: reader.read_i32()?,
            generation_center_chunk_x: reader.read_i32()?,
            generation_center_chunk_z: reader.read_i32()?,
            generation_max_chunk_radius: reader.read_i32()?,
            generation_request_rate_limit: reader.read_i32()?,
            real_time_updates_enabled: reader.read_bool()?,
            real_time_update_distance: reader.read_i32()?,
            sync_on_load_enabled: reader.read_bool()?,
            max_sync_on_load_request_distance: reader.read_i32()?,
            sync_on_load_rate_limit: reader.read_i32()?,
            player_bandwidth_limit: reader.read_i32()?,
        })
    }
}

/// DH's bandwidth merge: 0 means unlimited, so the result is the smaller non-zero limit.
fn merge_bandwidth(server: i32, client: i32) -> i32 {
    match (server > 0, client > 0) {
        (false, false) => 0,
        (true, false) => server,
        (false, true) => client,
        (true, true) => server.min(client),
    }
}

#[cfg(test)]
mod tests {
    use super::{GenerationPlan, SessionConfig};
    use crate::config::DhConfig;
    use crate::protocol::codec::{DhReader, DhWriter};

    fn round_trip(config: &SessionConfig) -> SessionConfig {
        let mut writer = DhWriter::default();
        config.encode(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = DhReader::new(&bytes);
        let decoded = SessionConfig::decode(&mut reader)
            .unwrap_or_else(|error| panic!("session config should decode: {error}"));
        reader
            .finish()
            .unwrap_or_else(|error| panic!("session config should be exact: {error}"));
        decoded
    }

    fn distinct_config() -> SessionConfig {
        SessionConfig {
            generation_plan: GenerationPlan::ChunksOnly,
            max_generation_request_distance: 1,
            generation_center_chunk_x: 2,
            generation_center_chunk_z: 3,
            generation_max_chunk_radius: 4,
            generation_request_rate_limit: 5,
            real_time_updates_enabled: false,
            real_time_update_distance: 6,
            sync_on_load_enabled: true,
            max_sync_on_load_request_distance: 7,
            sync_on_load_rate_limit: 8,
            player_bandwidth_limit: 9,
        }
    }

    #[test]
    fn session_config_round_trips_all_twelve_fields() {
        let config = distinct_config();

        assert_eq!(round_trip(&config), config);
    }

    #[test]
    fn session_config_wire_layout_is_fixed() {
        let mut writer = DhWriter::default();
        distinct_config().encode(&mut writer);
        let bytes = writer.into_bytes();

        // 1 plan byte, 5 ints, 1 bool, 1 int, 1 bool, 3 ints.
        assert_eq!(bytes.len(), 1 + 5 * 4 + 1 + 4 + 1 + 3 * 4);
        assert_eq!(bytes[0], 2, "plan is the enum ordinal");
        assert_eq!(&bytes[1..5], &1_i32.to_be_bytes());
        assert_eq!(
            bytes[21], 0,
            "real-time flag follows the five generation ints"
        );
    }

    #[test]
    fn from_config_never_disables_generation() {
        let config = SessionConfig::from_config(&DhConfig::default());

        assert_eq!(config.generation_plan, GenerationPlan::SurfaceThenChunks);
        assert_eq!(config.generation_request_rate_limit, 20);
        assert_eq!(config.player_bandwidth_limit, 500);
    }

    #[test]
    fn merge_takes_min_and_and() {
        let server = SessionConfig {
            generation_request_rate_limit: 20,
            player_bandwidth_limit: 500,
            real_time_updates_enabled: true,
            generation_max_chunk_radius: 100,
            ..distinct_config()
        };
        let client = SessionConfig {
            generation_request_rate_limit: 10,
            player_bandwidth_limit: 0,
            real_time_updates_enabled: false,
            generation_max_chunk_radius: 7,
            ..distinct_config()
        };

        let merged = SessionConfig::merge(&server, &client);

        assert_eq!(merged.generation_request_rate_limit, 10);
        assert_eq!(
            merged.player_bandwidth_limit, 500,
            "min of the non-zero values"
        );
        assert!(!merged.real_time_updates_enabled);
        assert_eq!(
            merged.generation_max_chunk_radius, 100,
            "bounds come from the server"
        );
    }

    #[test]
    fn merge_bandwidth_zero_on_both_sides_is_unlimited() {
        let config = SessionConfig {
            player_bandwidth_limit: 0,
            ..distinct_config()
        };

        assert_eq!(
            SessionConfig::merge(&config, &config).player_bandwidth_limit,
            0
        );
    }

    #[test]
    fn merge_disabled_if_either_side_disables() {
        let enabled = SessionConfig {
            generation_plan: GenerationPlan::SurfaceThenChunks,
            ..distinct_config()
        };
        let disabled = SessionConfig {
            generation_plan: GenerationPlan::Disabled,
            ..distinct_config()
        };

        assert_eq!(
            SessionConfig::merge(&enabled, &disabled).generation_plan,
            GenerationPlan::Disabled
        );
        assert_eq!(
            SessionConfig::merge(&disabled, &enabled).generation_plan,
            GenerationPlan::Disabled
        );
    }

    #[test]
    fn merge_plan_keeps_only_shared_capabilities() {
        let server = SessionConfig {
            generation_plan: GenerationPlan::SurfaceThenChunks,
            ..distinct_config()
        };
        let client = SessionConfig {
            generation_plan: GenerationPlan::SurfaceOnly,
            ..distinct_config()
        };

        assert_eq!(
            SessionConfig::merge(&server, &client).generation_plan,
            GenerationPlan::SurfaceOnly
        );
    }
}
