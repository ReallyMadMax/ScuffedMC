//! Vanilla `/particle` command.

use std::sync::Arc;

use glam::DVec3;
use steel_utils::{Identifier, translations};
use text_components::TextComponent;

use super::super::{
    brigadier::{ArgumentType, CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::player::Player;

/// Whether particles are sent with the override-limiter flag and long range.
#[derive(Clone, Copy)]
enum Mode {
    Normal,
    Force,
}

impl Mode {
    const fn literal(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Force => "force",
        }
    }

    const fn is_forced(self) -> bool {
        matches!(self, Self::Force)
    }
}

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("particle"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    let count = argument("count", ArgumentType::integer(0, i32::MAX))
        .executes(|context| execute(context, Mode::Normal, &all_players(context)))
        .then(mode_command(Mode::Force))
        .then(mode_command(Mode::Normal));
    let speed = argument("speed", ArgumentType::float(0.0, f32::MAX)).then(count);
    let delta = argument("delta", SteelArgumentType::vec3(false)).then(speed);
    let pos = argument("pos", SteelArgumentType::vec3(true))
        .executes(|context| execute(context, Mode::Normal, &all_players(context)))
        .then(delta);
    let name = argument("name", SteelArgumentType::particle())
        .executes(|context| execute(context, Mode::Normal, &all_players(context)))
        .then(pos);
    literal("particle").then(name)
}

fn mode_command(mode: Mode) -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal(mode.literal())
        .executes(move |context| execute(context, mode, &all_players(context)))
        .then(
            argument("viewers", SteelArgumentType::players())
                .executes(move |context| execute(context, mode, &context.players("viewers")?)),
        )
}

fn all_players(context: &SteelCommandContext<CommandSource>) -> Vec<Arc<Player>> {
    context.source().server().get_players()
}

/// Reads an argument that only some branches of the command parse: `None` when this
/// branch did not parse it, while a failure reading a parsed argument still propagates.
fn optional_argument<T>(
    context: &SteelCommandContext<CommandSource>,
    name: &str,
    read: impl FnOnce(&SteelCommandContext<CommandSource>, &str) -> Result<T, CommandSyntaxError>,
) -> Result<Option<T>, CommandSyntaxError> {
    if context.argument(name).is_err() {
        return Ok(None);
    }
    read(context, name).map(Some)
}

/// Omitted arguments use vanilla's defaults: the source position, no spread,
/// no speed, and a count of zero.
fn execute(
    context: &SteelCommandContext<CommandSource>,
    mode: Mode,
    viewers: &[Arc<Player>],
) -> Result<i32, CommandSyntaxError> {
    let source = context.source();
    let particle = context.particle("name")?;
    let position = optional_argument(context, "pos", SteelCommandContext::coordinates)?
        .map_or_else(|| source.position(), |pos| pos.position(source));
    let delta = optional_argument(context, "delta", SteelCommandContext::coordinates)?
        .map_or(DVec3::ZERO, |delta| delta.position(source));
    let speed = optional_argument(context, "speed", SteelCommandContext::float)?.unwrap_or(0.0);
    let count = optional_argument(context, "count", SteelCommandContext::integer)?.unwrap_or(0);

    let world = source.world();
    let mut shown_to = 0;
    for viewer in viewers {
        if world.send_particles_to(
            viewer,
            particle.clone(),
            mode.is_forced(),
            false,
            position,
            count,
            delta,
            f64::from(speed),
        ) {
            shown_to += 1;
        }
    }

    if shown_to == 0 {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_PARTICLE_FAILED,
        )));
    }

    let message = translations::COMMANDS_PARTICLE_SUCCESS
        .message([particle.particle_type().key.to_string()])
        .component();
    source.send_success(&message, true);
    Ok(shown_to)
}

#[cfg(test)]
mod tests;
