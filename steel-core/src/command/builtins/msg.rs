//! Vanilla `/msg` command and its `/tell` and `/w` aliases.
//!
//! Steel has no text-filtering support, so vanilla's filtered-message branch
//! (`shouldFilterMessageTo` and the `chat.filtered_full` notice) never applies.

use std::sync::Arc;

use steel_registry::{RegistryEntry, vanilla_chat_types};
use steel_utils::Identifier;

use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::{
    entity::Entity as _,
    player::{Player, chat::OutgoingChatMessage},
};

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("msg"), |_| command())
        .alias("tell")
        .alias("w")
        .default_access()
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("msg").then(
        argument("targets", SteelArgumentType::players())
            .then(argument("message", SteelArgumentType::message()).executes(msg)),
    )
}

fn msg(context: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let players = context.players("targets")?;
    let message = context
        .message("message")?
        .resolve_component(context.source())?;
    let outgoing = OutgoingChatMessage::from_command(context.source(), "message", message);
    send_message(context.source(), &players, &outgoing);
    i32::try_from(players.len())
        .map_err(|_| CommandSyntaxError::dynamic("Target count exceeds the command result range"))
}

fn send_message(source: &CommandSource, players: &[Arc<Player>], outgoing: &OutgoingChatMessage) {
    let incoming_chat_type =
        source.bind_chat_type(vanilla_chat_types::MSG_COMMAND_INCOMING.id() as i32);

    for player in players {
        let mut outgoing_chat_type =
            source.bind_chat_type(vanilla_chat_types::MSG_COMMAND_OUTGOING.id() as i32);
        outgoing_chat_type.target_name = Some(player.display_name());
        source.send_chat_message(outgoing, &outgoing_chat_type);
        outgoing.send_to_player(player, &incoming_chat_type);
    }
}

#[cfg(test)]
mod tests;
