use steel_registry::particle_type::{DustParticleOptions, ParticleData};
use steel_registry::vanilla_particle_types;
use steel_utils::RgbColor;
use steel_utils::text::DisplayResolutor;

use super::*;

fn parse_particle(input: &str) -> Result<ParticleData, CommandSyntaxError> {
    init_vanilla_registry();
    let dispatcher = resource_dispatcher(SteelArgumentType::particle());
    let input = format!("resource {input}");
    let parse = dispatcher.parse(&input, TestSource::new());
    let chain = dispatcher.context_chain(parse)?;
    chain.top_context().particle("value").cloned()
}

fn error_text(input: &str) -> (String, Option<usize>) {
    let Err(error) = parse_particle(input) else {
        panic!("{input} should be rejected");
    };
    let CommandSyntaxErrorKind::Dynamic(component) = error.kind() else {
        panic!("{input} should fail with a translated dynamic error");
    };
    (component.to_plain(&DisplayResolutor), error.cursor())
}

#[test]
fn particle_argument_reads_a_type_and_its_snbt_options() {
    assert_eq!(
        parse_particle("flame"),
        Ok(ParticleData::simple(&vanilla_particle_types::FLAME))
    );
    assert_eq!(
        parse_particle("minecraft:dust{color:16711680,scale:2.0f}"),
        Ok(ParticleData::new(
            &vanilla_particle_types::DUST,
            DustParticleOptions::new(RgbColor::new(0xFF_0000), 2.0)
        ))
    );
    // Vanilla's unit codec ignores any options given to a simple particle.
    assert_eq!(
        parse_particle("flame{scale:2.0f}"),
        Ok(ParticleData::simple(&vanilla_particle_types::FLAME))
    );
}

#[test]
fn particle_argument_reports_vanilla_errors() {
    assert_eq!(
        error_text("minecraft:nope"),
        (
            "Unknown particle: minecraft:nope".to_owned(),
            Some("resource minecraft:nope".len())
        )
    );
    // Options are decoded from an empty map when no SNBT follows the type.
    assert_eq!(
        error_text("dust"),
        (
            "Can't parse particle options: No key color".to_owned(),
            None
        )
    );
    assert_eq!(
        error_text("dust{color:0,scale:9.0f}"),
        (
            "Can't parse particle options: Value must be within range [0.01;4.0]: 9.0".to_owned(),
            None
        )
    );
}

#[test]
fn particle_argument_propagates_snbt_syntax_errors() {
    let Err(error) = parse_particle("dust{color:") else {
        panic!("truncated SNBT should be rejected");
    };
    let CommandSyntaxErrorKind::Dynamic(component) = error.kind() else {
        panic!("SNBT failure should be a dynamic command error");
    };
    assert!(matches!(
        &component.content,
        Content::Translate(message) if message.key.starts_with("snbt.parser.")
    ));
}

#[test]
fn particle_argument_suggests_registered_particle_types() {
    init_vanilla_registry();
    let dispatcher = resource_dispatcher(SteelArgumentType::particle());
    let parse = dispatcher.parse("resource minecraft:dust_c", TestSource::new());
    let Ok(suggestions) = dispatcher.completion_suggestions(&parse) else {
        panic!("particle suggestions should build");
    };
    let suggestions = suggestions
        .list()
        .iter()
        .map(Suggestion::text)
        .collect::<Vec<_>>();
    assert_eq!(suggestions, ["minecraft:dust_color_transition"]);
}
