//! Vanilla recipe-book displays: what the client draws for a recipe and its slots.

use std::io::{Error, Result, Write};
use std::ops::Range;

use rustc_hash::FxHashMap;
use steel_utils::Identifier;

use steel_utils::codec::VarInt;
use steel_utils::serial::{ReadFrom, WriteTo};

use crate::RegistryEntry as _;
use crate::item_stack_template::ItemStackTemplate;
use crate::items::ItemRef;
use crate::recipe::{Ingredient, RecipeBookCategoryRef, UntypedRecipeRef};
use crate::registry::holder::RegistryHolder;
use crate::trim_pattern::TrimPatternRef;
use crate::{vanilla_recipe_display_types, vanilla_slot_display_types};

/// Vanilla `SlotDisplay`: how one recipe slot is drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotDisplay {
    /// `minecraft:empty`.
    Empty,
    /// `minecraft:any_fuel`.
    AnyFuel,
    /// `minecraft:with_any_potion`.
    WithAnyPotion(Box<SlotDisplay>),
    /// `minecraft:only_with_component`, with the component type's network id.
    OnlyWithComponent {
        display: Box<SlotDisplay>,
        component_id: usize,
    },
    /// `minecraft:item`.
    Item(ItemRef),
    /// `minecraft:item_stack`.
    ItemStack(ItemStackTemplate),
    /// `minecraft:tag`: an item holder set, named tag or direct list.
    Tag(Ingredient),
    /// `minecraft:dyed`.
    Dyed {
        dye: Box<SlotDisplay>,
        target: Box<SlotDisplay>,
    },
    /// `minecraft:smithing_trim`.
    SmithingTrim {
        base: Box<SlotDisplay>,
        material: Box<SlotDisplay>,
        pattern: TrimPatternRef,
    },
    /// `minecraft:with_remainder`.
    WithRemainder {
        input: Box<SlotDisplay>,
        remainder: Box<SlotDisplay>,
    },
    /// `minecraft:composite`.
    Composite(Vec<SlotDisplay>),
}

impl SlotDisplay {
    const fn type_id(&self) -> i32 {
        match self {
            Self::Empty => vanilla_slot_display_types::EMPTY,
            Self::AnyFuel => vanilla_slot_display_types::ANY_FUEL,
            Self::WithAnyPotion(_) => vanilla_slot_display_types::WITH_ANY_POTION,
            Self::OnlyWithComponent { .. } => vanilla_slot_display_types::ONLY_WITH_COMPONENT,
            Self::Item(_) => vanilla_slot_display_types::ITEM,
            Self::ItemStack(_) => vanilla_slot_display_types::ITEM_STACK,
            Self::Tag(_) => vanilla_slot_display_types::TAG,
            Self::Dyed { .. } => vanilla_slot_display_types::DYED,
            Self::SmithingTrim { .. } => vanilla_slot_display_types::SMITHING_TRIM,
            Self::WithRemainder { .. } => vanilla_slot_display_types::WITH_REMAINDER,
            Self::Composite(_) => vanilla_slot_display_types::COMPOSITE,
        }
    }
}

fn write_id(id: usize, writer: &mut impl Write) -> Result<()> {
    let id = i32::try_from(id).map_err(|_| Error::other(format!("Registry id too large: {id}")))?;
    VarInt(id).write(writer)
}

/// Vanilla `SlotDisplay.STREAM_CODEC`: the type's registry id, then its fields.
impl WriteTo for SlotDisplay {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.type_id()).write(writer)?;
        match self {
            Self::Empty | Self::AnyFuel => Ok(()),
            Self::WithAnyPotion(display) => display.write(writer),
            Self::OnlyWithComponent {
                display,
                component_id,
            } => {
                display.write(writer)?;
                write_id(*component_id, writer)
            }
            Self::Item(item) => write_id(item.id(), writer),
            Self::ItemStack(stack) => stack.write(writer),
            Self::Tag(items) => items.write(writer),
            Self::Dyed { dye, target } => {
                dye.write(writer)?;
                target.write(writer)
            }
            Self::SmithingTrim {
                base,
                material,
                pattern,
            } => {
                base.write(writer)?;
                material.write(writer)?;
                RegistryHolder::Reference(*pattern).write(writer)
            }
            Self::WithRemainder { input, remainder } => {
                input.write(writer)?;
                remainder.write(writer)
            }
            Self::Composite(contents) => write_list(contents, writer),
        }
    }
}

fn write_list(displays: &[SlotDisplay], writer: &mut impl Write) -> Result<()> {
    let len = i32::try_from(displays.len())
        .map_err(|_| Error::other(format!("Too many slot displays: {}", displays.len())))?;
    VarInt(len).write(writer)?;
    for display in displays {
        display.write(writer)?;
    }
    Ok(())
}

/// Vanilla `RecipeDisplay`: how the recipe book draws one recipe.
#[derive(Debug, Clone, PartialEq)]
pub enum RecipeDisplay {
    /// `minecraft:crafting_shapeless`.
    Shapeless {
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    /// `minecraft:crafting_shaped`.
    Shaped {
        width: i32,
        height: i32,
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    /// `minecraft:furnace`.
    Furnace {
        ingredient: SlotDisplay,
        fuel: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
        duration: i32,
        experience: f32,
    },
    /// `minecraft:stonecutter`.
    Stonecutter {
        input: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    /// `minecraft:smithing`.
    Smithing {
        template: SlotDisplay,
        base: SlotDisplay,
        addition: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
    },
}

/// Vanilla `RecipeDisplay.STREAM_CODEC`: the type's registry id, then its fields.
impl WriteTo for RecipeDisplay {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        match self {
            Self::Shapeless {
                ingredients,
                result,
                station,
            } => {
                VarInt(vanilla_recipe_display_types::CRAFTING_SHAPELESS).write(writer)?;
                write_list(ingredients, writer)?;
                result.write(writer)?;
                station.write(writer)
            }
            Self::Shaped {
                width,
                height,
                ingredients,
                result,
                station,
            } => {
                VarInt(vanilla_recipe_display_types::CRAFTING_SHAPED).write(writer)?;
                VarInt(*width).write(writer)?;
                VarInt(*height).write(writer)?;
                write_list(ingredients, writer)?;
                result.write(writer)?;
                station.write(writer)
            }
            Self::Furnace {
                ingredient,
                fuel,
                result,
                station,
                duration,
                experience,
            } => {
                VarInt(vanilla_recipe_display_types::FURNACE).write(writer)?;
                ingredient.write(writer)?;
                fuel.write(writer)?;
                result.write(writer)?;
                station.write(writer)?;
                VarInt(*duration).write(writer)?;
                experience.write(writer)
            }
            Self::Stonecutter {
                input,
                result,
                station,
            } => {
                VarInt(vanilla_recipe_display_types::STONECUTTER).write(writer)?;
                input.write(writer)?;
                result.write(writer)?;
                station.write(writer)
            }
            Self::Smithing {
                template,
                base,
                addition,
                result,
                station,
            } => {
                VarInt(vanilla_recipe_display_types::SMITHING).write(writer)?;
                template.write(writer)?;
                base.write(writer)?;
                addition.write(writer)?;
                result.write(writer)?;
                station.write(writer)
            }
        }
    }
}

/// Vanilla `RecipeDisplayId`: a display's index in the server's display list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecipeDisplayId(pub i32);

impl WriteTo for RecipeDisplayId {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.0).write(writer)
    }
}

impl ReadFrom for RecipeDisplayId {
    fn read(data: &mut std::io::Cursor<&[u8]>) -> Result<Self> {
        Ok(Self(VarInt::read(data)?.0))
    }
}

/// Vanilla `RecipeDisplayEntry`: one recipe-book entry the client can show.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeDisplayEntry {
    pub id: RecipeDisplayId,
    pub display: RecipeDisplay,
    /// Vanilla's per-server group number, shared by recipes with the same group string.
    pub group: Option<i32>,
    pub category: RecipeBookCategoryRef,
    /// The placement ingredients the client checks to grey out uncraftable recipes;
    /// `None` for special recipes.
    pub crafting_requirements: Option<Vec<Ingredient>>,
}

/// Vanilla `RecipeDisplayEntry.STREAM_CODEC`.
impl WriteTo for RecipeDisplayEntry {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        self.id.write(writer)?;
        self.display.write(writer)?;
        // `ByteBufCodecs.OPTIONAL_VAR_INT`: empty is 0, a value is written plus one.
        VarInt(self.group.map_or(0, |group| group + 1)).write(writer)?;
        write_id(self.category.id(), writer)?;
        match &self.crafting_requirements {
            Some(requirements) => {
                true.write(writer)?;
                let len = i32::try_from(requirements.len()).map_err(|_| {
                    Error::other(format!("Too many requirements: {}", requirements.len()))
                })?;
                VarInt(len).write(writer)?;
                for ingredient in requirements {
                    ingredient.write(writer)?;
                }
                Ok(())
            }
            None => false.write(writer),
        }
    }
}

pub(crate) mod recipes;

/// Every recipe's displays, numbered once when the recipe registry freezes
/// (vanilla `RecipeManager.unpackRecipeInfo`).
pub(crate) struct RecipeDisplays {
    entries: Vec<RecipeDisplayEntry>,
    owners: Vec<UntypedRecipeRef>,
    by_recipe: FxHashMap<Identifier, Range<usize>>,
}

impl RecipeDisplays {
    /// Numbers displays across all recipes in registry order. Group ids count up per
    /// distinct group string, for every recipe whether or not it has displays.
    pub(crate) fn build(recipes: impl Iterator<Item = UntypedRecipeRef>) -> Self {
        let mut entries = Vec::new();
        let mut owners = Vec::new();
        let mut by_recipe = FxHashMap::default();
        let mut groups: FxHashMap<String, i32> = FxHashMap::default();
        for recipe in recipes {
            let group = recipe.group().map(|group| {
                let next = i32::try_from(groups.len()).unwrap_or(i32::MAX);
                *groups.entry(group.to_owned()).or_insert(next)
            });
            let crafting_requirements = (!recipe.is_special())
                .then(|| {
                    recipe
                        .placement()
                        .map(|placement| placement.ingredients.clone())
                })
                .map(Option::unwrap_or_default);
            let category = recipes::recipe_book_category(recipe);
            let start = entries.len();
            for display in recipe.data().display(recipe.recipe_type()) {
                let id = RecipeDisplayId(i32::try_from(entries.len()).unwrap_or(i32::MAX));
                entries.push(RecipeDisplayEntry {
                    id,
                    display,
                    group,
                    category,
                    crafting_requirements: crafting_requirements.clone(),
                });
                owners.push(recipe);
            }
            by_recipe.insert(recipe.key().clone(), start..entries.len());
        }
        Self {
            entries,
            owners,
            by_recipe,
        }
    }

    pub(crate) fn entries(&self) -> &[RecipeDisplayEntry] {
        &self.entries
    }

    pub(crate) fn by_id(
        &self,
        id: RecipeDisplayId,
    ) -> Option<(&RecipeDisplayEntry, UntypedRecipeRef)> {
        let index = usize::try_from(id.0).ok()?;
        Some((self.entries.get(index)?, *self.owners.get(index)?))
    }

    pub(crate) fn for_recipe(&self, key: &Identifier) -> &[RecipeDisplayEntry] {
        self.by_recipe
            .get(key)
            .and_then(|range| self.entries.get(range.clone()))
            .unwrap_or_default()
    }
}

pub use recipes::recipe_book_category;

#[cfg(test)]
mod tests;
