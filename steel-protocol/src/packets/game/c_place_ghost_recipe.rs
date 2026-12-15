//! Vanilla `ClientboundPlaceGhostRecipePacket`: show a recipe's missing ingredients.

use std::io::{Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_PLACE_GHOST_RECIPE;
use steel_registry::recipe::display::RecipeDisplay;
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

/// Draws `display` as a ghost recipe in container `container_id`.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_PLACE_GHOST_RECIPE)]
pub struct CPlaceGhostRecipe {
    pub container_id: i32,
    pub display: &'static RecipeDisplay,
}

impl WriteTo for CPlaceGhostRecipe {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.container_id).write(writer)?;
        self.display.write(writer)
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{REGISTRY, init_vanilla_registry};
    use steel_utils::serial::WriteTo;

    use super::CPlaceGhostRecipe;

    #[test]
    fn place_ghost_recipe_writes_container_then_display() {
        init_vanilla_registry();
        let display = &REGISTRY.recipes.displays()[0].display;
        let mut bytes = Vec::new();
        assert!(
            CPlaceGhostRecipe {
                container_id: 5,
                display,
            }
            .write(&mut bytes)
            .is_ok()
        );
        let mut expected = vec![5];
        assert!(display.write(&mut expected).is_ok());
        assert_eq!(bytes, expected);
    }
}
