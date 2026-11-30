//! Vanilla `ParticleArgument`: a particle type id with optional SNBT options.

use simdnbt::owned::NbtCompound;
use steel_registry::particle_type::ParticleData;
use steel_registry::{REGISTRY, RegistryExt as _};
use steel_utils::nbt::parse_snbt_compound_argument;
use steel_utils::translations;
use text_components::TextComponent;

use super::argument::parse_identifier;
use super::suggestions::suggest_resources;
use crate::command::brigadier::{
    CommandSyntaxError, CommandSyntaxErrorKind, StringReader, SuggestionsBuilder,
};

/// Opens the SNBT options compound that may follow the particle type id.
const OPTIONS_START: char = '{';
/// Reported if the SNBT parser's cursor is not on a UTF-8 boundary.
const INVALID_OPTIONS_CURSOR: &str = "Invalid particle options cursor";

pub(super) fn parse_particle(
    reader: &mut StringReader<'_>,
) -> Result<ParticleData, CommandSyntaxError> {
    let key = parse_identifier(reader)?;
    let Some(particle_type) = REGISTRY.particle_types.by_key(&key) else {
        let message = translations::PARTICLE_NOT_FOUND.message([key.to_string()]);
        return Err(dynamic_error(reader, message.component()));
    };

    let options = if reader.peek() == Some(OPTIONS_START) {
        parse_options(reader)?
    } else {
        NbtCompound::new()
    };
    particle_type.read_nbt(&options).map_err(|error| {
        CommandSyntaxError::dynamic(
            translations::PARTICLE_INVALID_OPTIONS
                .message([error.to_string()])
                .component(),
        )
    })
}

fn parse_options(reader: &mut StringReader<'_>) -> Result<NbtCompound, CommandSyntaxError> {
    let (options, consumed) = match parse_snbt_compound_argument(reader.remaining()) {
        Ok(parsed) => parsed,
        Err(error) => {
            if !reader.advance_bytes(error.cursor()) {
                return Err(dynamic_error(reader, INVALID_OPTIONS_CURSOR));
            }
            return Err(dynamic_error(reader, error.component()));
        }
    };
    if !reader.advance_bytes(consumed) {
        return Err(dynamic_error(reader, INVALID_OPTIONS_CURSOR));
    }
    Ok(options)
}

fn dynamic_error(
    reader: &StringReader<'_>,
    message: impl Into<TextComponent>,
) -> CommandSyntaxError {
    reader.error(CommandSyntaxErrorKind::Dynamic(Box::new(message.into())))
}

pub(super) fn suggest_particles(builder: &mut SuggestionsBuilder<'_>) {
    suggest_resources(
        REGISTRY
            .particle_types
            .iter()
            .map(|(_, particle_type)| &particle_type.key),
        builder,
    );
}
