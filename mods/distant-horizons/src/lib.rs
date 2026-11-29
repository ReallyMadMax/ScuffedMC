//! Distant Horizons server support for Steel.
//!
//! Serves Distant Horizons (protocol 16) clients level-of-detail data built on demand from the
//! chunks the server already has, and pushes updates when blocks change or new terrain is
//! generated. Compiled into the `steel` binary through its `distant-horizons` feature.

pub mod config;
pub mod lod;
pub mod protocol;
pub mod service;
pub mod session;

use std::path::Path;
use std::sync::Arc;

use steel_core::extensions::ServerExtensions;
use steel_utils::Identifier;

use self::config::{DhConfig, DhSetupError};
use self::service::DhService;
use self::service::handler::DhChannelHandler;
use self::service::updates::DhWorldListener;

/// The play-phase custom payload channel Distant Horizons uses for every message.
pub const DH_CHANNEL: Identifier = Identifier::new_static("distant_horizons", "msg");
/// Config file name inside the server's config directory.
const CONFIG_FILE_NAME: &str = "distant_horizons.toml";

/// Loads `<config_dir>/distant_horizons.toml` and registers Distant Horizons support.
///
/// # Errors
/// Returns an error when the config cannot be loaded or the channel cannot be registered.
pub fn register(extensions: &mut ServerExtensions, config_dir: &Path) -> Result<(), DhSetupError> {
    let config = DhConfig::load_or_create(&config_dir.join(CONFIG_FILE_NAME))?;
    if !config.enabled {
        log::info!("Distant Horizons support is disabled in {CONFIG_FILE_NAME}");
        return Ok(());
    }
    let service = Arc::new(DhService::new(config));
    extensions
        .channels
        .register(DH_CHANNEL, DhChannelHandler::new(Arc::clone(&service)))?;
    extensions
        .world_listeners
        .register(Arc::new(DhWorldListener::new(service)));
    log::info!(
        "Distant Horizons support enabled (protocol {})",
        protocol::PROTOCOL_VERSION
    );
    Ok(())
}
