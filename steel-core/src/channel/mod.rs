//! Plugin channels: custom payload channels that compile-in mods register at startup.
//!
//! Vanilla ignores every serverbound custom payload. Steel dispatches payloads on registered
//! channels to their handlers, announces those channels to clients with `minecraft:register`,
//! and tracks the channels each client registered.

mod client_channels;
mod handler;
mod registry;

pub use client_channels::{ClientChannels, MAX_CHANNEL_NAME_LENGTH, MAX_CLIENT_CHANNELS};
pub use handler::{ChannelExecution, CustomPayloadHandler};
pub use registry::{ChannelHandlers, ChannelRegistrationError, ChannelRegistry};
