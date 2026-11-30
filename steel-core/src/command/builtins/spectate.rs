//! Vanilla `/spectate` command.

use std::sync::Arc;

use steel_utils::{Identifier, translations};
use text_components::TextComponent;

use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::{
    entity::{Entity as _, SharedEntity},
    player::Player,
};

/// Entity types with this client tracking range are never sent to clients.
const UNTRACKED_RANGE: i32 = 0;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("spectate"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("spectate")
        .executes(|ctx: &SteelCommandContext<CommandSource>| {
            spectate(ctx.source(), None, source_player(ctx)?)
        })
        .then(
            argument("target", SteelArgumentType::entity())
                .executes(|ctx: &SteelCommandContext<CommandSource>| {
                    let target = ctx.entity("target")?;
                    spectate(ctx.source(), Some(&target), source_player(ctx)?)
                })
                .then(argument("player", SteelArgumentType::player()).executes(
                    |ctx: &SteelCommandContext<CommandSource>| {
                        let target = ctx.entity("target")?;
                        let player = ctx.player("player")?;
                        spectate(ctx.source(), Some(&target), &player)
                    },
                )),
        )
}

fn source_player(
    context: &SteelCommandContext<CommandSource>,
) -> Result<&Arc<Player>, CommandSyntaxError> {
    context.source().player().ok_or_else(|| {
        CommandSyntaxError::dynamic(TextComponent::from(
            &translations::PERMISSIONS_REQUIRES_PLAYER,
        ))
    })
}

fn spectate(
    source: &CommandSource,
    target: Option<&SharedEntity>,
    player: &Player,
) -> Result<i32, CommandSyntaxError> {
    if target.is_some_and(|target| target.id() == player.id()) {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_SPECTATE_SELF,
        )));
    }

    if !player.is_spectator() {
        let message =
            translations::COMMANDS_SPECTATE_NOT_SPECTATOR.message([player.display_name()]);
        return Err(CommandSyntaxError::dynamic(message.component()));
    }

    if let Some(target) = target
        && target.entity_type().client_tracking_range == UNTRACKED_RANGE
    {
        let message =
            translations::COMMANDS_SPECTATE_CANNOT_SPECTATE.message([target.display_name()]);
        return Err(CommandSyntaxError::dynamic(message.component()));
    }

    player.set_camera(target);
    let message = match target {
        Some(target) => {
            translations::COMMANDS_SPECTATE_SUCCESS_STARTED.message([target.display_name()])
        }
        None => translations::COMMANDS_SPECTATE_SUCCESS_STOPPED.msg(),
    };
    source.send_success(&message.component(), false);
    Ok(1)
}

#[cfg(test)]
mod tests;
