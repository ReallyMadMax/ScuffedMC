//! Ingredient matching for recipes.

use std::io::{Error, Result, Write};

use steel_utils::Identifier;
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

use super::display::SlotDisplay;

use crate::{
    REGISTRY, RegistryEntry as _, TaggedRegistryExt, item_stack::ItemStack, items::ItemRef,
};

/// Represents what items can satisfy a recipe slot.
/// Matches Java's `Ingredient` class.
#[derive(Debug, Clone)]
pub enum Ingredient {
    /// Matches nothing (empty slot required).
    Empty,
    /// Matches a single specific item.
    Item(ItemRef),
    /// Matches any item in a tag.
    Tag(Identifier),
    /// Matches any of the listed items (OR).
    Choice(&'static [ItemRef]),
}

impl Ingredient {
    /// Tests if the given item stack satisfies this ingredient.
    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        match self {
            Self::Empty => stack.is_empty(),
            Self::Item(item) => !stack.is_empty() && *item == stack.item,
            Self::Tag(tag) => {
                if stack.is_empty() {
                    return false;
                }
                REGISTRY.items.is_in_tag(stack.item, tag)
            }
            Self::Choice(items) => {
                if stack.is_empty() {
                    return false;
                }
                items.contains(&stack.item)
            }
        }
    }

    /// Vanilla `Ingredient.acceptsItem`: whether `item` is in this ingredient's holder set.
    #[must_use]
    pub fn accepts_item(&self, item: ItemRef) -> bool {
        match self {
            Self::Empty => false,
            Self::Item(expected) => *expected == item,
            Self::Tag(tag) => REGISTRY.items.is_in_tag(item, tag),
            Self::Choice(items) => items.contains(&item),
        }
    }

    /// Returns true if this ingredient matches an empty slot.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// Returns all items that could satisfy this ingredient (for recipe book display).
    #[must_use]
    pub fn get_items(&self) -> Vec<ItemRef> {
        match self {
            Self::Empty => Vec::new(),
            Self::Item(item) => vec![*item],
            Self::Tag(tag) => REGISTRY.items.get_tag(tag).unwrap_or_default(),
            Self::Choice(items) => items.to_vec(),
        }
    }

    /// Vanilla `Ingredient.display`: the recipe book draws an ingredient as its item holder set.
    /// Vanilla has no empty ingredient; an empty pattern slot is drawn as `SlotDisplay.Empty`.
    #[must_use]
    pub fn display(&self) -> SlotDisplay {
        if self.is_empty() {
            SlotDisplay::Empty
        } else {
            SlotDisplay::Tag(self.clone())
        }
    }

    /// Compares two ingredients for equality (used for symmetry detection).
    #[must_use]
    pub fn eq_ingredient(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (Self::Item(a), Self::Item(b)) => a == b,
            (Self::Tag(a), Self::Tag(b)) => a == b,
            (Self::Choice(a), Self::Choice(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y)
            }
            _ => false,
        }
    }
}

impl PartialEq for Ingredient {
    fn eq(&self, other: &Self) -> bool {
        self.eq_ingredient(other)
    }
}

/// Holder-set length prefix marking a named tag instead of a direct list.
const HOLDER_SET_TAG_MARKER: i32 = 0;
/// Direct holder-set lengths are written offset by one to leave room for the tag marker.
const HOLDER_SET_DIRECT_OFFSET: i32 = 1;

fn write_item_id(item: ItemRef, writer: &mut impl Write) -> Result<()> {
    let id = i32::try_from(item.id())
        .map_err(|_| Error::other(format!("Item id is too large: {}", item.id())))?;
    VarInt(id).write(writer)
}

fn write_direct(items: &[ItemRef], writer: &mut impl Write) -> Result<()> {
    let count = i32::try_from(items.len())
        .ok()
        .and_then(|count| count.checked_add(HOLDER_SET_DIRECT_OFFSET))
        .ok_or_else(|| Error::other(format!("Ingredient too large: {}", items.len())))?;
    VarInt(count).write(writer)?;
    for item in items {
        write_item_id(item, writer)?;
    }
    Ok(())
}

/// Vanilla `Ingredient.CONTENTS_STREAM_CODEC`: the ingredient's item holder set.
impl WriteTo for Ingredient {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        match self {
            Self::Empty => write_direct(&[], writer),
            Self::Item(item) => write_direct(&[*item], writer),
            Self::Choice(items) => write_direct(items, writer),
            Self::Tag(tag) => {
                VarInt(HOLDER_SET_TAG_MARKER).write(writer)?;
                tag.write(writer)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::codec::VarInt;
    use steel_utils::serial::WriteTo;

    use crate::{RegistryEntry as _, init_vanilla_registry, vanilla_items};

    use super::Ingredient;

    fn encode(ingredient: &Ingredient) -> Vec<u8> {
        let mut bytes = Vec::new();
        ingredient.write(&mut bytes).expect("ingredient encodes");
        bytes
    }

    fn var_int(value: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        VarInt(i32::try_from(value).expect("small test value"))
            .write(&mut bytes)
            .expect("varint encodes");
        bytes
    }

    #[test]
    fn single_item_encodes_as_a_one_entry_direct_holder_set() {
        init_vanilla_registry();
        let id = vanilla_items::STONE.id();

        let bytes = encode(&Ingredient::Item(&vanilla_items::STONE));

        assert_eq!(bytes, [var_int(2), var_int(id)].concat());
    }

    #[test]
    fn tag_encodes_as_a_named_holder_set() {
        init_vanilla_registry();
        let tag = steel_utils::Identifier::vanilla_static("planks");
        let mut expected = var_int(0);
        tag.write(&mut expected).expect("identifier encodes");

        assert_eq!(encode(&Ingredient::Tag(tag)), expected);
    }
}
