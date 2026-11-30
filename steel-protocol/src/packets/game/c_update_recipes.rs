use std::io::{Error, Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_UPDATE_RECIPES;
use steel_registry::recipe::{RecipePropertySet, StonecutterRecipeRef};
use steel_registry::vanilla_slot_display_types;
use steel_utils::Identifier;
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

/// Vanilla `ClientboundUpdateRecipesPacket`: recipe property sets and the stonecutter
/// selection list, which clients need to filter slots and index stonecutter buttons.
#[derive(ClientPacket)]
#[packet_id(Play = C_UPDATE_RECIPES)]
pub struct CUpdateRecipes {
    /// Vanilla `itemSets`.
    pub property_sets: &'static [(&'static Identifier, RecipePropertySet)],
    /// Vanilla `stonecutterRecipes`, written with `SingleInputSet.noRecipeCodec`.
    pub stonecutter_recipes: &'static [StonecutterRecipeRef],
}

fn write_len(len: usize, writer: &mut impl Write) -> Result<()> {
    let len = i32::try_from(len).map_err(|_| Error::other(format!("List too large: {len}")))?;
    VarInt(len).write(writer)
}

impl WriteTo for CUpdateRecipes {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        write_len(self.property_sets.len(), writer)?;
        for (key, set) in self.property_sets {
            key.write(writer)?;
            let ids = set.item_ids();
            write_len(ids.len(), writer)?;
            for id in ids {
                let id = i32::try_from(id)
                    .map_err(|_| Error::other(format!("Item id is too large: {id}")))?;
                VarInt(id).write(writer)?;
            }
        }

        write_len(self.stonecutter_recipes.len(), writer)?;
        for recipe in self.stonecutter_recipes {
            let data = recipe.data();
            // `SingleInputEntry`: the input ingredient, then the option's `SlotDisplay`,
            // which vanilla `StonecutterRecipe.resultDisplay` builds as an item stack display.
            data.ingredient.write(writer)?;
            VarInt(vanilla_slot_display_types::ITEM_STACK).write(writer)?;
            data.result.write(writer)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_registry::{REGISTRY, init_vanilla_registry};
    use steel_utils::serial::ReadFrom;

    use super::*;

    fn read_var_int(cursor: &mut Cursor<&[u8]>) -> i32 {
        VarInt::read(cursor).expect("varint").0
    }

    #[test]
    fn property_sets_are_written_as_keyed_item_id_lists() {
        init_vanilla_registry();
        let packet = CUpdateRecipes {
            property_sets: REGISTRY.recipes.property_sets(),
            stonecutter_recipes: &[],
        };
        let mut bytes = Vec::new();
        packet.write(&mut bytes).expect("packet encodes");

        let mut cursor = Cursor::new(bytes.as_slice());
        let set_count = read_var_int(&mut cursor);
        assert_eq!(set_count as usize, packet.property_sets.len());
        for (key, set) in packet.property_sets {
            assert_eq!(&Identifier::read(&mut cursor).expect("key"), *key);
            let ids: Vec<_> = (0..read_var_int(&mut cursor))
                .map(|_| read_var_int(&mut cursor) as usize)
                .collect();
            assert_eq!(ids, set.item_ids());
        }
        assert_eq!(read_var_int(&mut cursor), 0, "empty stonecutter list");
        assert_eq!(cursor.position() as usize, bytes.len());
    }

    #[test]
    fn stonecutter_entries_write_ingredient_then_item_stack_display() {
        init_vanilla_registry();
        let recipes = &REGISTRY.recipes.stonecutter_recipes()[..1];
        let packet = CUpdateRecipes {
            property_sets: &[],
            stonecutter_recipes: recipes,
        };
        let mut bytes = Vec::new();
        packet.write(&mut bytes).expect("packet encodes");

        let mut expected = Vec::new();
        VarInt(0).write(&mut expected).expect("no property sets");
        VarInt(1).write(&mut expected).expect("one entry");
        recipes[0]
            .data()
            .ingredient
            .write(&mut expected)
            .expect("ingredient");
        VarInt(vanilla_slot_display_types::ITEM_STACK)
            .write(&mut expected)
            .expect("display type");
        recipes[0]
            .data()
            .result
            .write(&mut expected)
            .expect("result");
        assert_eq!(bytes, expected);
    }
}
