//! Startup extensions that compile-in mod crates hand to the server.

use crate::channel::ChannelRegistry;
use crate::command::CommandRegistry;

/// Everything mods register before the server starts.
#[derive(Default)]
pub struct ServerExtensions {
    /// Commands merged after Steel's built-ins.
    pub commands: CommandRegistry,
    /// Plugin channels and their handlers.
    pub channels: ChannelRegistry,
}
