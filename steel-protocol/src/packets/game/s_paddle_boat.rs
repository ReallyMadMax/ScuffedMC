use steel_macros::{ReadFrom, ServerPacket};

/// Serverbound boat paddle state, sent while a player steers a boat.
#[derive(ReadFrom, Clone, Debug, ServerPacket)]
pub struct SPaddleBoat {
    pub left: bool,
    pub right: bool,
}
