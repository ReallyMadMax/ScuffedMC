//! Vanilla `/effect` command.

use std::{borrow::Cow, slice, sync::Arc};

use steel_registry::mob_effect::MobEffectRef;
use steel_utils::{Identifier, translations};
use text_components::{
    TextComponent,
    translation::{TranslatedMessage, Translation},
};

use super::super::{
    brigadier::{ArgumentType, CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use crate::behavior::MOB_EFFECT_BEHAVIORS;
use crate::entity::{MobEffectInstance, SharedEntity};

/// Duration, in ticks, given when `/effect give` has no explicit `seconds` argument.
const DEFAULT_DURATION_TICKS: i32 = 600;
/// Duration, in ticks, given to an instantaneous effect without an explicit `seconds` argument.
const DEFAULT_INSTANTANEOUS_DURATION_TICKS: i32 = 1;
const TICKS_PER_SECOND: i32 = 20;
/// The `seconds` value that `/effect give ... infinite` hands to the duration calculation.
const INFINITE_SECONDS: i32 = -1;
const MAX_SECONDS: i32 = 1_000_000;
const MAX_AMPLIFIER: i32 = 255;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("effect"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("effect")
        .then(
            literal("clear").executes(clear_source_effects).then(
                argument("targets", SteelArgumentType::entities())
                    .executes(clear_effects)
                    .then(
                        argument("effect", SteelArgumentType::mob_effect()).executes(clear_effect),
                    ),
            ),
        )
        .then(
            literal("give").then(
                argument("targets", SteelArgumentType::entities()).then(
                    argument("effect", SteelArgumentType::mob_effect())
                        .executes(|context| give_effect(context, None, 0, true))
                        .then(
                            argument("seconds", ArgumentType::integer(1, MAX_SECONDS))
                                .executes(|context| {
                                    give_effect(context, Some(context.integer("seconds")?), 0, true)
                                })
                                .then(amplifier_node(false)),
                        )
                        .then(
                            literal("infinite")
                                .executes(|context| {
                                    give_effect(context, Some(INFINITE_SECONDS), 0, true)
                                })
                                .then(amplifier_node(true)),
                        ),
                ),
            ),
        )
}

/// The `amplifier [hideParticles]` tail shared by the timed and `infinite` branches.
fn amplifier_node(infinite: bool) -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    let seconds = move |context: &SteelCommandContext<CommandSource>| {
        if infinite {
            Ok(INFINITE_SECONDS)
        } else {
            context.integer("seconds")
        }
    };
    argument("amplifier", ArgumentType::integer(0, MAX_AMPLIFIER))
        .executes(move |context| {
            give_effect(
                context,
                Some(seconds(context)?),
                context.integer("amplifier")?,
                true,
            )
        })
        .then(
            argument("hideParticles", ArgumentType::bool()).executes(move |context| {
                give_effect(
                    context,
                    Some(seconds(context)?),
                    context.integer("amplifier")?,
                    !context.boolean("hideParticles")?,
                )
            }),
        )
}

fn is_instantaneous(effect: MobEffectRef) -> bool {
    MOB_EFFECT_BEHAVIORS
        .get_behavior(effect)
        .as_instantaneous()
        .is_some()
}

fn compute_duration_in_ticks(seconds: Option<i32>, effect: MobEffectRef) -> i32 {
    match seconds {
        Some(seconds) if is_instantaneous(effect) => seconds,
        Some(INFINITE_SECONDS) => INFINITE_SECONDS,
        Some(seconds) => seconds * TICKS_PER_SECOND,
        None if is_instantaneous(effect) => DEFAULT_INSTANTANEOUS_DURATION_TICKS,
        None => DEFAULT_DURATION_TICKS,
    }
}

fn give_effect(
    context: &SteelCommandContext<CommandSource>,
    seconds: Option<i32>,
    amplifier: i32,
    particles: bool,
) -> Result<i32, CommandSyntaxError> {
    let targets = context.entities("targets")?;
    let effect = context.mob_effect("effect")?;
    let duration = compute_duration_in_ticks(seconds, effect);
    let source_entity = context.source().entity();

    let mut tracker = ResponseTracker::default();
    for target in &targets {
        let Some(living) = target.as_living_entity() else {
            continue;
        };
        let instance = MobEffectInstance::with_duration(effect, duration, amplifier)
            .with_visible(particles)
            .with_show_icon(particles);
        let changed =
            living.add_mob_effect_with_source(instance, source_entity.map(|entity| &**entity));
        tracker.track(target, changed);
    }

    tracker.throw_if_zero(&translations::COMMANDS_EFFECT_GIVE_FAILED)?;
    // Vanilla also passes `duration / 20` as a third translation argument. The typed
    // `Translation<2>` cannot carry it, and the vanilla language strings never use it.
    let message = match tracker.only_non_zero_element() {
        Some(target) => translations::COMMANDS_EFFECT_GIVE_SUCCESS_SINGLE
            .message([effect_display_name(effect), target.display_name()]),
        None => translations::COMMANDS_EFFECT_GIVE_SUCCESS_MULTIPLE.message([
            effect_display_name(effect),
            tracker.non_zero_count_component(),
        ]),
    };
    context.source().send_success(&message.component(), true);
    Ok(tracker.total_value)
}

fn clear_source_effects(
    context: &SteelCommandContext<CommandSource>,
) -> Result<i32, CommandSyntaxError> {
    let Some(entity) = context.source().entity() else {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::PERMISSIONS_REQUIRES_ENTITY,
        )));
    };
    clear_all(context, slice::from_ref(entity))
}

fn clear_effects(context: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let targets = context.entities("targets")?;
    clear_all(context, &targets)
}

fn clear_all(
    context: &SteelCommandContext<CommandSource>,
    targets: &[SharedEntity],
) -> Result<i32, CommandSyntaxError> {
    let mut tracker = ResponseTracker::default();
    for target in targets {
        if let Some(living) = target.as_living_entity() {
            tracker.track(target, living.remove_all_mob_effects());
        }
    }

    tracker.throw_if_zero(&translations::COMMANDS_EFFECT_CLEAR_EVERYTHING_FAILED)?;
    let message = match tracker.only_non_zero_element() {
        Some(target) => translations::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_SINGLE
            .message([target.display_name()]),
        None => translations::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_MULTIPLE
            .message([tracker.non_zero_count_component()]),
    };
    context.source().send_success(&message.component(), true);
    Ok(tracker.total_value)
}

fn clear_effect(context: &SteelCommandContext<CommandSource>) -> Result<i32, CommandSyntaxError> {
    let targets = context.entities("targets")?;
    let effect = context.mob_effect("effect")?;

    let mut tracker = ResponseTracker::default();
    for target in &targets {
        if let Some(living) = target.as_living_entity() {
            tracker.track(target, living.remove_mob_effect(effect));
        }
    }

    tracker.throw_if_zero(&translations::COMMANDS_EFFECT_CLEAR_SPECIFIC_FAILED)?;
    let message = match tracker.only_non_zero_element() {
        Some(target) => translations::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_SINGLE
            .message([effect_display_name(effect), target.display_name()]),
        None => translations::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_MULTIPLE.message([
            effect_display_name(effect),
            tracker.non_zero_count_component(),
        ]),
    };
    context.source().send_success(&message.component(), true);
    Ok(tracker.total_value)
}

/// The translated mob-effect name (vanilla `MobEffect.getDisplayName`).
fn effect_display_name(effect: MobEffectRef) -> TextComponent {
    TextComponent::translated(TranslatedMessage {
        key: Cow::Owned(format!(
            "effect.{}.{}",
            effect.key.namespace,
            effect.key.path.replace('/', ".")
        )),
        args: None,
        fallback: None,
    })
}

/// The non-zero half of vanilla's `CommandResponseTracker`: sums per-target results and
/// remembers the single target that changed, if exactly one did.
#[derive(Default)]
struct ResponseTracker {
    total_value: i32,
    non_zero_count: usize,
    only_non_zero_element: Option<SharedEntity>,
}

impl ResponseTracker {
    fn track(&mut self, element: &SharedEntity, value: bool) {
        if !value {
            return;
        }
        self.total_value += 1;
        self.non_zero_count += 1;
        self.only_non_zero_element = (self.non_zero_count == 1).then(|| Arc::clone(element));
    }

    fn throw_if_zero(&self, failure: &'static Translation<0>) -> Result<(), CommandSyntaxError> {
        if self.non_zero_count == 0 {
            return Err(CommandSyntaxError::dynamic(TextComponent::from(failure)));
        }
        Ok(())
    }

    const fn only_non_zero_element(&self) -> Option<&SharedEntity> {
        self.only_non_zero_element.as_ref()
    }

    fn non_zero_count_component(&self) -> TextComponent {
        TextComponent::plain(self.non_zero_count.to_string())
    }
}

#[cfg(test)]
mod tests;
