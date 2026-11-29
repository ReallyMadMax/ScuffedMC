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

use steel_utils::Identifier;

/// The play-phase custom payload channel Distant Horizons uses for every message.
pub const DH_CHANNEL: Identifier = Identifier::new_static("distant_horizons", "msg");
