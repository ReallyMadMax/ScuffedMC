//! Clientbound packet listing a merchant's offers for the open merchant menu.

use std::io::{Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_MERCHANT_OFFERS;
use steel_registry::trading::MerchantOffers;
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

/// Vanilla `ClientboundMerchantOffersPacket`.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_MERCHANT_OFFERS)]
pub struct CMerchantOffers {
    /// The merchant menu's container id.
    pub container_id: i32,
    /// The offers, in display order.
    pub offers: MerchantOffers,
    /// The merchant's level, shown next to its name.
    pub villager_level: i32,
    /// The merchant's experience.
    pub villager_xp: i32,
    /// Whether the menu shows the level progress bar.
    pub show_progress: bool,
    /// Whether the merchant restocks.
    pub can_restock: bool,
}

impl WriteTo for CMerchantOffers {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.container_id).write(writer)?;
        self.offers.write(writer)?;
        VarInt(self.villager_level).write(writer)?;
        VarInt(self.villager_xp).write(writer)?;
        self.show_progress.write(writer)?;
        self.can_restock.write(writer)
    }
}
