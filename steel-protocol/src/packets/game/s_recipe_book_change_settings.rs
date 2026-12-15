//! Vanilla `ServerboundRecipeBookChangeSettingsPacket`: the player opened, closed or
//! filtered a recipe book.

use steel_macros::{ReadFrom, ServerPacket};

/// Vanilla `RecipeBookType`, read as its ordinal.
#[derive(ReadFrom, Clone, Copy, Debug, PartialEq, Eq)]
#[read(as = VarInt)]
pub enum RecipeBookType {
    Crafting = 0,
    Furnace = 1,
    BlastFurnace = 2,
    Smoker = 3,
}

/// New settings for one recipe book.
#[derive(ReadFrom, ServerPacket, Clone, Debug)]
pub struct SRecipeBookChangeSettings {
    pub book_type: RecipeBookType,
    pub is_open: bool,
    pub is_filtering: bool,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_utils::serial::ReadFrom;

    use super::{RecipeBookType, SRecipeBookChangeSettings};

    #[test]
    fn change_settings_reads_type_open_filtering() {
        let bytes = [2_u8, 1, 0];
        let Ok(packet) = SRecipeBookChangeSettings::read(&mut Cursor::new(&bytes[..])) else {
            panic!("the packet decodes");
        };
        assert_eq!(packet.book_type, RecipeBookType::BlastFurnace);
        assert!(packet.is_open);
        assert!(!packet.is_filtering);
    }
}
