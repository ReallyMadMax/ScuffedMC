//! Vanilla `/attribute` command.

use std::borrow::Cow;

use steel_registry::attribute::{AttributeModifierOperation, AttributeRef};
use steel_utils::{Identifier, java::double_to_string, translations};
use text_components::{TextComponent, translation::TranslatedMessage};

use super::super::{
    brigadier::{ArgumentType, CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::entity::{LivingEntity, SharedEntity, attribute::AttributeModifier};

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("attribute"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("attribute").then(
        argument("target", SteelArgumentType::entity()).then(
            argument("attribute", SteelArgumentType::attribute())
                .then(
                    literal("get")
                        .executes(|context| get_attribute_value(context, 1.0))
                        .then(scale_node(|context, scale| {
                            get_attribute_value(context, scale)
                        })),
                )
                .then(
                    literal("base")
                        .then(literal("set").then(
                            argument("value", double_argument()).executes(set_attribute_base),
                        ))
                        .then(
                            literal("get")
                                .executes(|context| get_attribute_base(context, 1.0))
                                .then(scale_node(|context, scale| {
                                    get_attribute_base(context, scale)
                                })),
                        )
                        .then(literal("reset").executes(reset_attribute_base)),
                )
                .then(
                    literal("modifier")
                        .then(
                            literal("add").then(
                                argument("id", SteelArgumentType::identifier()).then(
                                    argument("value", double_argument())
                                        .then(operation_node(AttributeModifierOperation::AddValue))
                                        .then(operation_node(
                                            AttributeModifierOperation::AddMultipliedBase,
                                        ))
                                        .then(operation_node(
                                            AttributeModifierOperation::AddMultipliedTotal,
                                        )),
                                ),
                            ),
                        )
                        .then(
                            literal("remove").then(
                                argument("id", SteelArgumentType::attribute_modifier_id())
                                    .executes(remove_modifier),
                            ),
                        )
                        .then(
                            literal("value").then(
                                literal("get").then(
                                    argument("id", SteelArgumentType::attribute_modifier_id())
                                        .executes(|context| get_attribute_modifier(context, 1.0))
                                        .then(scale_node(|context, scale| {
                                            get_attribute_modifier(context, scale)
                                        })),
                                ),
                            ),
                        ),
                ),
        ),
    )
}

const fn double_argument() -> ArgumentType {
    ArgumentType::double(f64::MIN, f64::MAX)
}

fn scale_node(
    execute: fn(&SteelCommandContext<CommandSource>, f64) -> Result<i32, CommandSyntaxError>,
) -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    argument("scale", double_argument())
        .executes(move |context| execute(context, context.double("scale")?))
}

fn operation_node(
    operation: AttributeModifierOperation,
) -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal(operation.name()).executes(move |context| add_modifier(context, operation))
}

fn get_attribute_value(
    context: &SteelCommandContext<CommandSource>,
    scale: f64,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let living = entity_with_attribute(&target, attribute)?;
    let Some(result) = living.attributes().lock().get_value(attribute) else {
        return Err(no_attribute_error(&target, attribute));
    };
    let message = translations::COMMANDS_ATTRIBUTE_VALUE_GET_SUCCESS.message([
        attribute_description(attribute),
        target.display_name(),
        double_component(result),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(scale_result(result, scale))
}

fn get_attribute_base(
    context: &SteelCommandContext<CommandSource>,
    scale: f64,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let living = entity_with_attribute(&target, attribute)?;
    let Some(result) = living.attributes().lock().get_base_value(attribute) else {
        return Err(no_attribute_error(&target, attribute));
    };
    let message = translations::COMMANDS_ATTRIBUTE_BASE_VALUE_GET_SUCCESS.message([
        attribute_description(attribute),
        target.display_name(),
        double_component(result),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(scale_result(result, scale))
}

fn get_attribute_modifier(
    context: &SteelCommandContext<CommandSource>,
    scale: f64,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let id = context.identifier("id")?;
    let living = entity_with_attribute(&target, attribute)?;
    let Some(result) = living.attributes().lock().get_modifier_value(attribute, id) else {
        return Err(no_modifier_error(&target, attribute, id));
    };
    let message = translations::COMMANDS_ATTRIBUTE_MODIFIER_VALUE_GET_SUCCESS.message([
        identifier_component(id),
        attribute_description(attribute),
        target.display_name(),
        double_component(result),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(scale_result(result, scale))
}

fn set_attribute_base(
    context: &SteelCommandContext<CommandSource>,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let value = context.double("value")?;
    let living = living_entity(&target)?;
    {
        let mut attributes = living.attributes().lock();
        if !attributes.has_attribute(attribute) {
            return Err(no_attribute_error(&target, attribute));
        }
        attributes.set_base_value(attribute, value);
    }
    let message = translations::COMMANDS_ATTRIBUTE_BASE_VALUE_SET_SUCCESS.message([
        attribute_description(attribute),
        target.display_name(),
        double_component(value),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(1)
}

fn reset_attribute_base(
    context: &SteelCommandContext<CommandSource>,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let living = living_entity(&target)?;
    let value = {
        let mut attributes = living.attributes().lock();
        if !attributes.reset_base_value(attribute) {
            return Err(no_attribute_error(&target, attribute));
        }
        attributes.get_base_value(attribute)
    };
    let Some(value) = value else {
        return Err(no_attribute_error(&target, attribute));
    };
    let message = translations::COMMANDS_ATTRIBUTE_BASE_VALUE_RESET_SUCCESS.message([
        attribute_description(attribute),
        target.display_name(),
        double_component(value),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(1)
}

fn add_modifier(
    context: &SteelCommandContext<CommandSource>,
    operation: AttributeModifierOperation,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let id = context.identifier("id")?;
    let amount = context.double("value")?;
    let living = living_entity(&target)?;
    {
        let mut attributes = living.attributes().lock();
        if !attributes.has_attribute(attribute) {
            return Err(no_attribute_error(&target, attribute));
        }
        let modifier = AttributeModifier {
            id: id.clone(),
            amount,
            operation,
        };
        if !attributes.add_modifier(attribute, modifier, true) {
            let message =
                translations::COMMANDS_ATTRIBUTE_FAILED_MODIFIER_ALREADY_PRESENT.message([
                    identifier_component(id),
                    attribute_description(attribute),
                    target.display_name(),
                ]);
            return Err(CommandSyntaxError::dynamic(message.component()));
        }
    }
    let message = translations::COMMANDS_ATTRIBUTE_MODIFIER_ADD_SUCCESS.message([
        identifier_component(id),
        attribute_description(attribute),
        target.display_name(),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(1)
}

fn remove_modifier(
    context: &SteelCommandContext<CommandSource>,
) -> Result<i32, CommandSyntaxError> {
    let target = context.entity("target")?;
    let attribute = context.attribute("attribute")?;
    let id = context.identifier("id")?;
    let living = living_entity(&target)?;
    {
        let mut attributes = living.attributes().lock();
        if !attributes.has_attribute(attribute) {
            return Err(no_attribute_error(&target, attribute));
        }
        if !attributes.remove_modifier(attribute, id) {
            return Err(no_modifier_error(&target, attribute, id));
        }
    }
    let message = translations::COMMANDS_ATTRIBUTE_MODIFIER_REMOVE_SUCCESS.message([
        identifier_component(id),
        attribute_description(attribute),
        target.display_name(),
    ]);
    context.source().send_success(&message.component(), false);
    Ok(1)
}

fn living_entity(target: &SharedEntity) -> Result<&dyn LivingEntity, CommandSyntaxError> {
    target.as_living_entity().ok_or_else(|| {
        let message =
            translations::COMMANDS_ATTRIBUTE_FAILED_ENTITY.message([target.display_name()]);
        CommandSyntaxError::dynamic(message.component())
    })
}

fn entity_with_attribute(
    target: &SharedEntity,
    attribute: AttributeRef,
) -> Result<&dyn LivingEntity, CommandSyntaxError> {
    let living = living_entity(target)?;
    if !living.attributes().lock().has_attribute(attribute) {
        return Err(no_attribute_error(target, attribute));
    }
    Ok(living)
}

fn no_attribute_error(target: &SharedEntity, attribute: AttributeRef) -> CommandSyntaxError {
    let message = translations::COMMANDS_ATTRIBUTE_FAILED_NO_ATTRIBUTE
        .message([target.display_name(), attribute_description(attribute)]);
    CommandSyntaxError::dynamic(message.component())
}

fn no_modifier_error(
    target: &SharedEntity,
    attribute: AttributeRef,
    id: &Identifier,
) -> CommandSyntaxError {
    let message = translations::COMMANDS_ATTRIBUTE_FAILED_NO_MODIFIER.message([
        attribute_description(attribute),
        target.display_name(),
        identifier_component(id),
    ]);
    CommandSyntaxError::dynamic(message.component())
}

const fn attribute_description(attribute: AttributeRef) -> TextComponent {
    TextComponent::translated(TranslatedMessage {
        key: Cow::Borrowed(attribute.translation_key),
        args: None,
        fallback: None,
    })
}

fn double_component(value: f64) -> TextComponent {
    TextComponent::plain(double_to_string(value))
}

fn identifier_component(id: &Identifier) -> TextComponent {
    TextComponent::plain(id.to_string())
}

/// Vanilla's `(int) (result * scale)`: truncates toward zero, saturates, and maps NaN to 0.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Java's double-to-int cast saturates, which `as` matches"
)]
fn scale_result(result: f64, scale: f64) -> i32 {
    (result * scale) as i32
}

#[cfg(test)]
mod tests;
