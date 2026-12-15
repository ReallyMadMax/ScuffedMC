//! Vanilla `ClientboundRecipeBookAddPacket`: recipes the player now knows.

use std::io::{Error, Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_RECIPE_BOOK_ADD;
use steel_registry::recipe::display::RecipeDisplayEntry;
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

/// Vanilla `Entry.FLAG_NOTIFICATION`: show the "new recipe" toast.
const FLAG_NOTIFICATION: u8 = 1;
/// Vanilla `Entry.FLAG_HIGHLIGHT`: mark the recipe as unseen in the book.
const FLAG_HIGHLIGHT: u8 = 2;

/// One recipe-book entry and how the client should announce it.
#[derive(Clone, Debug)]
pub struct RecipeBookAddEntry {
    pub contents: &'static RecipeDisplayEntry,
    pub notification: bool,
    pub highlight: bool,
}

/// Adds entries to the client's recipe book, replacing it first when `replace` is set.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_RECIPE_BOOK_ADD)]
pub struct CRecipeBookAdd {
    pub entries: Vec<RecipeBookAddEntry>,
    pub replace: bool,
}

impl WriteTo for CRecipeBookAdd {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        let len = i32::try_from(self.entries.len())
            .map_err(|_| Error::other(format!("Too many recipes: {}", self.entries.len())))?;
        VarInt(len).write(writer)?;
        for entry in &self.entries {
            entry.contents.write(writer)?;
            let mut flags = 0;
            if entry.notification {
                flags |= FLAG_NOTIFICATION;
            }
            if entry.highlight {
                flags |= FLAG_HIGHLIGHT;
            }
            flags.write(writer)?;
        }
        self.replace.write(writer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_registry::{REGISTRY, init_vanilla_registry};
    use steel_utils::codec::VarInt;
    use steel_utils::serial::{ReadFrom, WriteTo};

    use super::{CRecipeBookAdd, RecipeBookAddEntry};

    #[test]
    fn recipe_book_add_writes_entries_flags_then_replace() {
        init_vanilla_registry();
        let contents = &REGISTRY.recipes.displays()[0];
        let packet = CRecipeBookAdd {
            entries: vec![RecipeBookAddEntry {
                contents,
                notification: true,
                highlight: true,
            }],
            replace: true,
        };
        let mut bytes = Vec::new();
        assert!(packet.write(&mut bytes).is_ok());
        let mut entry = Vec::new();
        assert!(contents.write(&mut entry).is_ok());

        let mut cursor = Cursor::new(bytes.as_slice());
        assert!(matches!(VarInt::read(&mut cursor), Ok(VarInt(1))));
        let start = cursor.position() as usize;
        assert_eq!(&bytes[start..start + entry.len()], entry.as_slice());
        cursor.set_position((start + entry.len()) as u64);
        assert!(matches!(u8::read(&mut cursor), Ok(3)));
        assert!(matches!(bool::read(&mut cursor), Ok(true)));
        assert_eq!(cursor.position() as usize, bytes.len());
    }
}
