//! Vanilla `ServerRecipeBook`: the recipes one player knows, which of them are still new,
//! and how the player left each recipe book.

use std::mem;

use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use steel_protocol::packets::game::{
    CRecipeBookAdd, CRecipeBookRemove, CRecipeBookSettings, RecipeBookAddEntry, RecipeBookType,
    RecipeBookTypeState, SRecipeBookChangeSettings, SRecipeBookSeenRecipe,
};
use steel_registry::REGISTRY;
use steel_registry::item_stack::ItemStack;
use steel_registry::recipe::UntypedRecipeRef;
use steel_registry::vanilla_game_rules::LIMITED_CRAFTING;
use steel_utils::Identifier;

use crate::player::Player;
use crate::player::advancement::triggers;

/// The number of recipe books vanilla tracks settings for (`RecipeBookType`).
const RECIPE_BOOK_TYPES: usize = 4;

/// One recipe book's saved flags (vanilla `RecipeBookSettings.TypeSettings`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedBookSetting {
    /// Whether the book is open in its menu.
    pub open: bool,
    /// Whether the book only shows craftable recipes.
    pub filtering: bool,
}

/// The saved recipe book (vanilla `ServerRecipeBook.Packed`): settings, known recipes
/// (`recipes`) and the ones still new (`toBeDisplayed`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedRecipeBook {
    /// Per book type, in vanilla `RecipeBookType` order.
    #[serde(default)]
    pub settings: [PersistedBookSetting; RECIPE_BOOK_TYPES],
    /// The known recipes.
    #[serde(default)]
    pub recipes: Vec<Identifier>,
    /// The known recipes the player hasn't looked at yet.
    #[serde(default)]
    pub to_be_displayed: Vec<Identifier>,
}

/// One player's recipe book.
#[derive(Debug, Clone, Default)]
pub struct ServerRecipeBook {
    known: FxHashSet<Identifier>,
    /// Vanilla `highlight`: known recipes the player hasn't looked at yet.
    highlight: FxHashSet<Identifier>,
    settings: [RecipeBookTypeState; RECIPE_BOOK_TYPES],
    /// Whether the whole book still has to be sent, after loading the player's data.
    initial_send_pending: bool,
}

impl ServerRecipeBook {
    /// Vanilla `contains`.
    #[must_use]
    pub fn contains(&self, key: &Identifier) -> bool {
        self.known.contains(key)
    }

    /// Whether the client still marks this known recipe as new.
    #[must_use]
    pub fn is_highlighted(&self, key: &Identifier) -> bool {
        self.highlight.contains(key)
    }

    /// Vanilla `removeHighlight`.
    pub fn remove_highlight(&mut self, key: &Identifier) {
        self.highlight.remove(key);
    }

    /// Vanilla `setBookSetting`.
    pub const fn set_book_setting(&mut self, book: RecipeBookType, open: bool, filtering: bool) {
        self.settings[book as usize] = RecipeBookTypeState { open, filtering };
    }

    /// Marks the whole book to be sent on the next flush, as after loading player data.
    pub(crate) const fn mark_initial_send(&mut self) {
        self.initial_send_pending = true;
    }

    /// Vanilla `sendInitialRecipeBook`, once after a load: the settings, then every known
    /// recipe without a notification, replacing the client's book.
    pub fn take_initial_send(&mut self) -> Option<(CRecipeBookSettings, CRecipeBookAdd)> {
        if !mem::take(&mut self.initial_send_pending) {
            return None;
        }
        let entries = self
            .known
            .iter()
            .flat_map(|key| {
                let highlight = self.highlight.contains(key);
                REGISTRY
                    .recipes
                    .displays_for(key)
                    .iter()
                    .map(move |contents| RecipeBookAddEntry {
                        contents,
                        notification: false,
                        highlight,
                    })
            })
            .collect();
        Some((
            CRecipeBookSettings {
                states: self.settings,
            },
            CRecipeBookAdd {
                entries,
                replace: true,
            },
        ))
    }

    /// Vanilla `copyOverData`: keeps another incarnation's book without resending it.
    pub(crate) fn copy_from(&mut self, other: &Self) {
        self.known.clone_from(&other.known);
        self.highlight.clone_from(&other.highlight);
        self.settings = other.settings;
    }

    /// Vanilla `pack`.
    #[must_use]
    pub fn pack(&self) -> PersistedRecipeBook {
        let mut recipes: Vec<Identifier> = self.known.iter().cloned().collect();
        recipes.sort();
        let mut to_be_displayed: Vec<Identifier> = self.highlight.iter().cloned().collect();
        to_be_displayed.sort();
        PersistedRecipeBook {
            settings: self.settings.map(|state| PersistedBookSetting {
                open: state.open,
                filtering: state.filtering,
            }),
            recipes,
            to_be_displayed,
        }
    }

    /// Vanilla `loadUntrusted`, replacing the book (a domain switch loads another domain's
    /// book): keeps only recipes that exist, logging the rest, and sends the whole book on
    /// the next flush.
    pub fn load_untrusted(&mut self, data: &PersistedRecipeBook) {
        self.settings = data.settings.map(|setting| RecipeBookTypeState {
            open: setting.open,
            filtering: setting.filtering,
        });
        self.known = Self::recognized(&data.recipes);
        self.highlight = Self::recognized(&data.to_be_displayed);
        self.initial_send_pending = true;
    }

    fn recognized(keys: &[Identifier]) -> FxHashSet<Identifier> {
        keys.iter()
            .filter(|key| {
                let known = REGISTRY.recipes.by_key(key).is_some();
                if !known {
                    log::error!("Tried to load unrecognized recipe: {key} removed now.");
                }
                known
            })
            .cloned()
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn add_for_test(&mut self, recipe: UntypedRecipeRef, highlight: bool) {
        self.known.insert(recipe.key().clone());
        if highlight {
            self.highlight.insert(recipe.key().clone());
        }
    }
}

impl Player {
    /// Vanilla `ServerRecipeBook.addRecipes`: learns every recipe that is neither known nor
    /// special, marks it new, tells the client and fires `recipe_unlocked` for each.
    /// Returns how many recipe-book entries were sent.
    pub fn award_recipes(&self, recipes: &[UntypedRecipeRef]) -> usize {
        let mut entries = Vec::new();
        let mut unlocked = Vec::new();
        {
            let mut book = self.recipe_book.lock();
            for &recipe in recipes {
                if recipe.is_special() || !book.known.insert(recipe.key().clone()) {
                    continue;
                }
                book.highlight.insert(recipe.key().clone());
                let notification = recipe.show_notification();
                entries.extend(REGISTRY.recipes.displays_for(recipe.key()).iter().map(
                    |contents| RecipeBookAddEntry {
                        contents,
                        notification,
                        highlight: true,
                    },
                ));
                unlocked.push(recipe);
            }
        }
        for recipe in unlocked {
            triggers::recipe_unlocked(self, recipe);
        }
        let count = entries.len();
        if count > 0 {
            self.send_packet(CRecipeBookAdd {
                entries,
                replace: false,
            });
        }
        count
    }

    /// Vanilla `ServerPlayer.awardRecipesByKey`: unknown keys are skipped.
    pub fn award_recipes_by_key(&self, keys: &[Identifier]) -> usize {
        let recipes: Vec<UntypedRecipeRef> = keys
            .iter()
            .filter_map(|key| REGISTRY.recipes.by_key(key))
            .collect();
        self.award_recipes(&recipes)
    }

    /// Vanilla `ServerRecipeBook.removeRecipes`: forgets known recipes and removes all
    /// their entries from the client. Returns how many entries were removed.
    pub fn reset_recipes(&self, recipes: &[UntypedRecipeRef]) -> usize {
        let mut removed = Vec::new();
        {
            let mut book = self.recipe_book.lock();
            for recipe in recipes {
                if book.known.remove(recipe.key()) {
                    book.highlight.remove(recipe.key());
                    removed.extend(
                        REGISTRY
                            .recipes
                            .displays_for(recipe.key())
                            .iter()
                            .map(|entry| entry.id),
                    );
                }
            }
        }
        let count = removed.len();
        if count > 0 {
            self.send_packet(CRecipeBookRemove { recipes: removed });
        }
        count
    }

    /// Vanilla `RecipeCraftingHolder.setRecipeUsed(ServerPlayer, recipe)`'s check: under
    /// `doLimitedCrafting` only known or special recipes may be used.
    pub(crate) fn may_use_recipe(&self, recipe: UntypedRecipeRef) -> bool {
        recipe.is_special()
            || !self.get_world().get_game_rule(&LIMITED_CRAFTING)
            || self.recipe_book.lock().contains(recipe.key())
    }

    /// Vanilla `RecipeCraftingHolder.awardUsedRecipes`: fires `recipe_crafted` with the
    /// used stacks, then learns the recipe unless it is special. Call with no container
    /// locked: both fire triggers.
    pub(crate) fn award_used_recipes(&self, recipe: UntypedRecipeRef, used: &[ItemStack]) {
        triggers::recipe_crafted(self, recipe, used);
        if !recipe.is_special() {
            self.award_recipes(&[recipe]);
        }
    }

    /// Sends the whole recipe book if it was loaded since the last flush.
    pub(crate) fn flush_recipe_book(&self) {
        let Some((settings, add)) = self.recipe_book.lock().take_initial_send() else {
            return;
        };
        self.send_packet(settings);
        self.send_packet(add);
    }

    /// Vanilla `handleRecipeBookSeenRecipePacket`.
    pub(crate) fn handle_recipe_book_seen_recipe(&self, packet: SRecipeBookSeenRecipe) {
        if let Some((_, recipe)) = REGISTRY.recipes.display_by_id(packet.recipe) {
            self.recipe_book.lock().remove_highlight(recipe.key());
        }
    }

    /// Vanilla `handleRecipeBookChangeSettingsPacket`.
    pub(crate) fn handle_recipe_book_change_settings(&self, packet: SRecipeBookChangeSettings) {
        self.recipe_book.lock().set_book_setting(
            packet.book_type,
            packet.is_open,
            packet.is_filtering,
        );
    }
}

#[cfg(test)]
mod tests;
