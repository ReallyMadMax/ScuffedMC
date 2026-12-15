//! Vanilla `ClientboundRecipeBookRemovePacket`: displays the player no longer knows.

use steel_macros::{ClientPacket, WriteTo};
use steel_registry::packets::play::C_RECIPE_BOOK_REMOVE;
use steel_registry::recipe::display::RecipeDisplayId;

/// Removes these display ids from the client's recipe book.
#[derive(ClientPacket, WriteTo, Clone, Debug)]
#[packet_id(Play = C_RECIPE_BOOK_REMOVE)]
pub struct CRecipeBookRemove {
    pub recipes: Vec<RecipeDisplayId>,
}

#[cfg(test)]
mod tests {
    use steel_registry::recipe::display::RecipeDisplayId;
    use steel_utils::serial::WriteTo;

    use super::CRecipeBookRemove;

    #[test]
    fn recipe_book_remove_writes_display_ids() {
        let packet = CRecipeBookRemove {
            recipes: vec![RecipeDisplayId(3), RecipeDisplayId(300)],
        };
        let mut bytes = Vec::new();
        assert!(packet.write(&mut bytes).is_ok());
        assert_eq!(bytes, [2, 3, 0xAC, 0x02]);
    }
}
