//! Vanilla `/recipe (give|take) <targets> (*|<recipe>)`.

use std::sync::Arc;

use steel_registry::REGISTRY;
use steel_registry::recipe::UntypedRecipeRef;
use steel_utils::Identifier;
use steel_utils::translations::{
    COMMANDS_RECIPE_GIVE_FAILED, COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
    COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE, COMMANDS_RECIPE_TAKE_FAILED,
    COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE, COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
};
use text_components::TextComponent;
use text_components::translation::Translation;

use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::entity::Entity as _;
use crate::player::Player;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("recipe"), |_| command())
}

/// Whether the command gives or takes recipes, with its vanilla messages.
#[derive(Clone, Copy)]
enum Action {
    Give,
    Take,
}

impl Action {
    fn apply(self, player: &Player, recipes: &[UntypedRecipeRef]) -> usize {
        match self {
            Self::Give => player.award_recipes(recipes),
            Self::Take => player.reset_recipes(recipes),
        }
    }

    const fn failed(self) -> &'static Translation<0> {
        match self {
            Self::Give => &COMMANDS_RECIPE_GIVE_FAILED,
            Self::Take => &COMMANDS_RECIPE_TAKE_FAILED,
        }
    }

    const fn single(self) -> &'static Translation<2> {
        match self {
            Self::Give => &COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
            Self::Take => &COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
        }
    }

    const fn multiple(self) -> &'static Translation<2> {
        match self {
            Self::Give => &COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
            Self::Take => &COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
        }
    }
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("recipe")
        .then(branch("give", Action::Give))
        .then(branch("take", Action::Take))
}

fn branch(
    name: &'static str,
    action: Action,
) -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal(name).then(
        argument("targets", SteelArgumentType::players())
            .then(
                argument("recipe", SteelArgumentType::recipe())
                    .executes(move |context| one_recipe(context, action)),
            )
            .then(literal("*").executes(move |context| all_recipes(context, action))),
    )
}

fn one_recipe(
    context: &SteelCommandContext<CommandSource>,
    action: Action,
) -> Result<i32, CommandSyntaxError> {
    let recipe = context.recipe("recipe")?;
    perform(context, action, &[recipe])
}

fn all_recipes(
    context: &SteelCommandContext<CommandSource>,
    action: Action,
) -> Result<i32, CommandSyntaxError> {
    // Vanilla `RecipeManager.getLearnableRecipes`.
    let learnable: Vec<UntypedRecipeRef> = REGISTRY
        .recipes
        .iter()
        .filter(|recipe| !recipe.is_special())
        .collect();
    perform(context, action, &learnable)
}

/// Vanilla `giveRecipes` / `takeRecipes` with `CommandResponseTracker`'s non-zero
/// feedback: fails when no player changed, names the player when exactly one did.
fn perform(
    context: &SteelCommandContext<CommandSource>,
    action: Action,
    recipes: &[UntypedRecipeRef],
) -> Result<i32, CommandSyntaxError> {
    let mut total = 0_usize;
    let mut changed: Vec<Arc<Player>> = Vec::new();
    for player in context.players("targets")? {
        let count = action.apply(&player, recipes);
        total += count;
        if count > 0 {
            changed.push(player);
        }
    }
    if changed.is_empty() {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            action.failed(),
        )));
    }
    let total_component = TextComponent::plain(total.to_string());
    let message = match changed.as_slice() {
        [player] => action
            .single()
            .message([total_component, player.display_name()]),
        players => action.multiple().message([
            total_component,
            TextComponent::plain(players.len().to_string()),
        ]),
    };
    context.source().send_success(&message.component(), true);
    Ok(i32::try_from(total).unwrap_or(i32::MAX))
}

#[cfg(test)]
mod tests;
