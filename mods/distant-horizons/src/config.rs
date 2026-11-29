//! `config/distant_horizons.toml`.
//!
//! Defaults mirror Distant Horizons' own server defaults.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use steel_core::channel::ChannelRegistrationError;
use thiserror::Error;
use toml::{de::Error as TomlDeError, ser::Error as TomlSerError};

/// Default furthest request distance, in chunks.
const DEFAULT_MAX_REQUEST_DISTANCE_CHUNKS: i32 = 4_096;
/// Default fetch requests per second, also the in-flight cap.
const DEFAULT_REQUEST_RATE_LIMIT: i32 = 20;
/// Default sync-on-load requests per second, also the in-flight cap.
const DEFAULT_SYNC_RATE_LIMIT: i32 = 50;
/// Default real-time update radius, in chunks.
const DEFAULT_REAL_TIME_PLAYER_DISTANCE_CHUNKS: i32 = 256;
/// Default delay between a change and its pushed update, in milliseconds.
const DEFAULT_UPDATE_BATCH_DELAY_MS: u64 = 2_000;
/// Default per-player bandwidth, in KB/s (0 = unlimited).
const DEFAULT_PLAYER_BANDWIDTH_LIMIT_KBPS: i32 = 500;

/// A Distant Horizons setup step failed at startup.
#[derive(Debug, Error)]
pub enum DhSetupError {
    /// The config file could not be read or written.
    #[error("failed to access {path}: {source}")]
    Io {
        /// Config file path.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: io::Error,
    },
    /// The config file is not valid.
    #[error("invalid Distant Horizons config {path}: {source}")]
    Config {
        /// Config file path.
        path: PathBuf,
        /// Parse error.
        #[source]
        source: TomlDeError,
    },
    /// The default config could not be serialized.
    #[error("failed to serialize the default Distant Horizons config: {0}")]
    Serialize(#[from] TomlSerError),
    /// The `distant_horizons:msg` channel could not be registered.
    #[error("failed to register the Distant Horizons channel: {0}")]
    Channel(#[from] ChannelRegistrationError),
}

/// How much of each column is described in LODs.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ColumnMode {
    /// Every block from the surface down to the lowest non-empty section.
    #[default]
    Full,
    /// Stops at the first solid ground; nothing below the surface leaves the server.
    Surface,
}

/// Area LODs are served for. A radius of 0 means unbounded.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct BoundsConfig {
    /// Centre chunk X.
    pub center_x: i32,
    /// Centre chunk Z.
    pub center_z: i32,
    /// Radius in chunks; 0 = unbounded.
    pub radius: i32,
}

/// Sync-on-load: the client asks whether areas it already has changed.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SyncOnLoadConfig {
    /// Whether sync requests are answered.
    pub enabled: bool,
    /// Furthest sync request distance, in chunks.
    pub max_request_distance: i32,
    /// Sync requests per second, also the in-flight cap.
    pub rate_limit: i32,
}

impl Default for SyncOnLoadConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_request_distance: DEFAULT_MAX_REQUEST_DISTANCE_CHUNKS,
            rate_limit: DEFAULT_SYNC_RATE_LIMIT,
        }
    }
}

/// Pushed updates when blocks change or terrain is generated.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RealTimeUpdatesConfig {
    /// Whether updates are pushed.
    pub enabled: bool,
    /// Players within this many chunks of a change receive it.
    pub player_distance: i32,
}

impl Default for RealTimeUpdatesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            player_distance: DEFAULT_REAL_TIME_PLAYER_DISTANCE_CHUNKS,
        }
    }
}

/// Distant Horizons server settings.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct DhConfig {
    /// Whether Distant Horizons support is active.
    pub enabled: bool,
    /// Full columns or surface-only columns (hides caves, ores and containers).
    pub column_mode: ColumnMode,
    /// Furthest fetch request distance, in chunks.
    pub max_request_distance: i32,
    /// Fetch requests per second, also the in-flight cap.
    pub request_rate_limit: i32,
    /// Delay between a change and its pushed update, in milliseconds.
    pub update_batch_delay_ms: u64,
    /// Per-player bandwidth, in KB/s; 0 = unlimited.
    pub player_bandwidth_limit: i32,
    /// Area LODs are served for.
    pub bounds: BoundsConfig,
    /// Sync-on-load settings.
    pub sync_on_load: SyncOnLoadConfig,
    /// Real-time update settings.
    pub real_time_updates: RealTimeUpdatesConfig,
}

impl Default for DhConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            column_mode: ColumnMode::Full,
            max_request_distance: DEFAULT_MAX_REQUEST_DISTANCE_CHUNKS,
            request_rate_limit: DEFAULT_REQUEST_RATE_LIMIT,
            update_batch_delay_ms: DEFAULT_UPDATE_BATCH_DELAY_MS,
            player_bandwidth_limit: DEFAULT_PLAYER_BANDWIDTH_LIMIT_KBPS,
            bounds: BoundsConfig::default(),
            sync_on_load: SyncOnLoadConfig::default(),
            real_time_updates: RealTimeUpdatesConfig::default(),
        }
    }
}

impl DhConfig {
    /// Loads `path`, writing the defaults there first when it does not exist.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read, written or parsed.
    pub fn load_or_create(path: &Path) -> Result<Self, DhSetupError> {
        let io_error = |source| DhSetupError::Io {
            path: path.to_path_buf(),
            source,
        };
        if !path.exists() {
            let config = Self::default();
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory).map_err(io_error)?;
            }
            fs::write(path, toml::to_string_pretty(&config)?).map_err(io_error)?;
            return Ok(config);
        }
        let contents = fs::read_to_string(path).map_err(io_error)?;
        toml::from_str(&contents).map_err(|source| DhSetupError::Config {
            path: path.to_path_buf(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{env, fs, process};

    use super::{ColumnMode, DhConfig, DhSetupError};

    static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    fn test_config_path(name: &str) -> PathBuf {
        let sequence = NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        env::temp_dir()
            .join(format!(
                "steel-dh-config-{name}-{}-{sequence}",
                process::id()
            ))
            .join("distant_horizons.toml")
    }

    fn load(path: &Path) -> Result<DhConfig, DhSetupError> {
        DhConfig::load_or_create(path)
    }

    #[test]
    fn missing_file_writes_defaults() {
        let path = test_config_path("missing");

        let config = load(&path).unwrap_or_else(|error| panic!("defaults should load: {error}"));

        assert_eq!(config.player_bandwidth_limit, 500);
        assert_eq!(config.update_batch_delay_ms, 2_000);
        assert_eq!(config.column_mode, ColumnMode::Full);
        assert!(path.exists());
        let reloaded =
            load(&path).unwrap_or_else(|error| panic!("written defaults should load: {error}"));
        assert_eq!(reloaded, config);
    }

    #[test]
    fn partial_file_keeps_defaults_for_missing_keys() {
        let path = test_config_path("partial");
        let Some(directory) = path.parent() else {
            panic!("test config path should have a parent");
        };
        fs::create_dir_all(directory).unwrap_or_else(|error| panic!("test dir: {error}"));
        fs::write(&path, "column_mode = \"surface\"\n")
            .unwrap_or_else(|error| panic!("test config should be written: {error}"));

        let config =
            load(&path).unwrap_or_else(|error| panic!("partial config should load: {error}"));

        assert_eq!(config.column_mode, ColumnMode::Surface);
        assert_eq!(config.request_rate_limit, 20);
        assert_eq!(config.real_time_updates.player_distance, 256);
    }

    #[test]
    fn invalid_column_mode_is_an_error() {
        let path = test_config_path("invalid");
        let Some(directory) = path.parent() else {
            panic!("test config path should have a parent");
        };
        fs::create_dir_all(directory).unwrap_or_else(|error| panic!("test dir: {error}"));
        fs::write(&path, "column_mode = \"xray\"\n")
            .unwrap_or_else(|error| panic!("test config should be written: {error}"));

        assert!(matches!(load(&path), Err(DhSetupError::Config { .. })));
    }
}
