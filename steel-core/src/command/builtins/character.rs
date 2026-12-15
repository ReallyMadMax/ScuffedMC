//! Administrative character reset. Reconnect through the normal pre-world gate.
use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use steel_utils::Identifier;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::from_steel("character"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("character").then(
        literal("reset").then(argument("player", SteelArgumentType::player()).executes(reset)),
    )
}

fn reset(ctx: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let source = ctx.source();
    let Some(store) = &source.server().heritage else {
        source.send_failure("Ancestry is disabled.".into());
        return Ok(0);
    };
    let player = ctx.player("player")?;
    let id = player.gameprofile.id();
    match store.reset(id) {
        Ok(true) => {
            player.disconnect("Character reset. Reconnect to choose your ancestry and class.");
            source.send_success(
                &format!("Reset character for {}.", player.gameprofile.name()).into(),
                true,
            );
            Ok(1)
        }
        Ok(false) => {
            source.send_failure("That player has no character.".into());
            Ok(0)
        }
        Err(error) => {
            tracing::error!(%error, %id, "Character reset failed");
            source.send_failure("Could not save the reset. Check the server log.".into());
            Ok(0)
        }
    }
}
