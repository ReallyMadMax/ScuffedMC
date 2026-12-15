//! Vanilla `ServerboundRecipeBookSeenRecipePacket`: the player looked at a new recipe.

use steel_macros::{ReadFrom, ServerPacket};
use steel_registry::recipe::display::RecipeDisplayId;

/// The display the player has now seen.
#[derive(ReadFrom, ServerPacket, Clone, Debug)]
pub struct SRecipeBookSeenRecipe {
    pub recipe: RecipeDisplayId,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_registry::recipe::display::RecipeDisplayId;
    use steel_utils::serial::ReadFrom;

    use super::SRecipeBookSeenRecipe;

    #[test]
    fn seen_recipe_reads_display_id() {
        let bytes = [0xAC_u8, 0x02];
        let Ok(packet) = SRecipeBookSeenRecipe::read(&mut Cursor::new(&bytes[..])) else {
            panic!("the packet decodes");
        };
        assert_eq!(packet.recipe, RecipeDisplayId(300));
    }
}
