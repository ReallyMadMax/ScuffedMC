//! Vanilla `ServerboundPlaceRecipePacket`: the player clicked a recipe in the book.

use steel_macros::{ReadFrom, ServerPacket};
use steel_registry::recipe::display::RecipeDisplayId;

/// Asks the server to move the recipe's ingredients into container `container_id`.
#[derive(ReadFrom, ServerPacket, Clone, Debug)]
pub struct SPlaceRecipe {
    #[read(as = VarInt)]
    pub container_id: i32,
    pub recipe: RecipeDisplayId,
    pub use_max_items: bool,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_registry::recipe::display::RecipeDisplayId;
    use steel_utils::serial::ReadFrom;

    use super::SPlaceRecipe;

    #[test]
    fn place_recipe_reads_container_id_display_and_max() {
        let bytes = [4_u8, 9, 1];
        let Ok(packet) = SPlaceRecipe::read(&mut Cursor::new(&bytes[..])) else {
            panic!("the packet decodes");
        };
        assert_eq!(packet.container_id, 4);
        assert_eq!(packet.recipe, RecipeDisplayId(9));
        assert!(packet.use_max_items);
    }
}
