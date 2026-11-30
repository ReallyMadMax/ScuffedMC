//! Serverbound packet for choosing an offer in the merchant menu.

use std::io::Cursor;

use steel_macros::ServerPacket;
use steel_utils::codec::VarInt;
use steel_utils::serial::ReadFrom;

/// Sent when the player clicks an offer in the merchant menu's list.
#[derive(ServerPacket, Clone, Debug)]
pub struct SSelectTrade {
    /// The index of the chosen offer.
    pub item: i32,
}

impl ReadFrom for SSelectTrade {
    fn read(data: &mut Cursor<&[u8]>) -> std::io::Result<Self> {
        Ok(Self {
            item: VarInt::read(data)?.0,
        })
    }
}
