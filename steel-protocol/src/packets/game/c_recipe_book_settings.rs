//! Vanilla `ClientboundRecipeBookSettingsPacket`: whether each book is open and filtering.

use std::io::{Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_RECIPE_BOOK_SETTINGS;
use steel_utils::serial::WriteTo;

/// Vanilla `RecipeBookSettings.TypeSettings`: one recipe book's open and filtering flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecipeBookTypeState {
    pub open: bool,
    pub filtering: bool,
}

/// The four recipe books' settings, in vanilla `RecipeBookType` order: crafting, furnace,
/// blast furnace, smoker.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_RECIPE_BOOK_SETTINGS)]
pub struct CRecipeBookSettings {
    pub states: [RecipeBookTypeState; 4],
}

impl WriteTo for CRecipeBookSettings {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        for state in &self.states {
            state.open.write(writer)?;
            state.filtering.write(writer)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::serial::WriteTo;

    use super::{CRecipeBookSettings, RecipeBookTypeState};

    #[test]
    fn recipe_book_settings_writes_four_open_filtering_pairs() {
        let mut states = [RecipeBookTypeState::default(); 4];
        states[0].open = true;
        states[3].filtering = true;
        let mut bytes = Vec::new();
        assert!(CRecipeBookSettings { states }.write(&mut bytes).is_ok());
        assert_eq!(bytes, [1, 0, 0, 0, 0, 0, 0, 1]);
    }
}
