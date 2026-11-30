//! Vanilla `/ride` command.

use std::sync::Arc;

use steel_registry::vanilla_entities;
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
use crate::entity::SharedEntity;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("ride"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("ride").then(
        argument("target", SteelArgumentType::entity())
            .then(
                literal("mount")
                    .then(argument("vehicle", SteelArgumentType::entity()).executes(mount)),
            )
            .then(literal("dismount").executes(dismount)),
    )
}

fn mount(context: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let vehicle = context.entity("vehicle")?;
    validate_mount(&target, &vehicle)?;

    if !target.start_riding_with_force(&vehicle, true) {
        let message = translations::COMMANDS_RIDE_MOUNT_FAILURE_GENERIC
            .message([target.display_name(), vehicle.display_name()]);
        return Err(CommandSyntaxError::dynamic(message.component()));
    }

    let message = translations::COMMANDS_RIDE_MOUNT_SUCCESS
        .message([target.display_name(), vehicle.display_name()]);
    context.source().send_success(&message.component(), true);
    Ok(1)
}

/// The checks vanilla makes before forcing `target` onto `vehicle`.
fn validate_mount(target: &SharedEntity, vehicle: &SharedEntity) -> Result<(), CommandSyntaxError> {
    if let Some(current_vehicle) = target.vehicle() {
        let message = translations::COMMANDS_RIDE_ALREADY_RIDING
            .message([target.display_name(), current_vehicle.display_name()]);
        return Err(CommandSyntaxError::dynamic(message.component()));
    }

    if vehicle.entity_type() == &vanilla_entities::PLAYER {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_RIDE_MOUNT_FAILURE_CANT_RIDE_PLAYERS,
        )));
    }

    if target.id() == vehicle.id() || target.has_indirect_passenger(vehicle.as_ref()) {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_RIDE_MOUNT_FAILURE_LOOP,
        )));
    }

    let same_level = match (target.level(), vehicle.level()) {
        (Some(target_level), Some(vehicle_level)) => Arc::ptr_eq(&target_level, &vehicle_level),
        (None, None) => true,
        _ => false,
    };
    if !same_level {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_RIDE_MOUNT_FAILURE_WRONG_DIMENSION,
        )));
    }
    Ok(())
}

fn dismount(context: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let Some(vehicle) = target.vehicle() else {
        let message = translations::COMMANDS_RIDE_NOT_RIDING.message([target.display_name()]);
        return Err(CommandSyntaxError::dynamic(message.component()));
    };

    target.stop_riding();
    let message = translations::COMMANDS_RIDE_DISMOUNT_SUCCESS
        .message([target.display_name(), vehicle.display_name()]);
    context.source().send_success(&message.component(), true);
    Ok(1)
}

#[cfg(test)]
mod tests;
