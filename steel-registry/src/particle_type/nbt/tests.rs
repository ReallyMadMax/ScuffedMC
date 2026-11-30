use glam::DVec3;
use steel_utils::nbt::parse_snbt_compound;
use steel_utils::{ArgbColor, BlockPos, Identifier, RgbColor};

use super::ParticleOptionsNbtError;
use crate::blocks::block_state_codec::BlockStateNbtError;
use crate::blocks::block_state_ext::BlockStateExt as _;
use crate::blocks::properties::{Axis, BlockStateProperties};
use crate::item_stack_template::ItemStackTemplate;
use crate::particle_type::{
    BlockParticleOption, ColorParticleOption, DustColorTransitionOptions, DustParticleOptions,
    GeyserBaseParticleOptions, GeyserParticleOptions, ItemParticleOption, ParticleData,
    ParticleTypeRef, PowerParticleOption, SculkChargeParticleOptions, ShriekParticleOption,
    SpellParticleOption, TrailParticleOption, VibrationParticleOption,
};
use crate::position_source::{BlockPositionSource, PositionSource};
use crate::vanilla_particle_types::{
    BLOCK, BLOCK_MARKER, DRAGON_BREATH, DUST, DUST_COLOR_TRANSITION, EFFECT, ENTITY_EFFECT, FLAME,
    GEYSER, GEYSER_BASE, ITEM, SCULK_CHARGE, SHRIEK, TRAIL, VIBRATION,
};
use crate::{init_vanilla_registry, vanilla_blocks, vanilla_items, vanilla_position_source_types};

/// `0xFF0000`, vanilla's redstone dust color.
const RED: i32 = 16_711_680;
/// Opaque white, vanilla's default spell particle color.
const WHITE: i32 = -1;

fn decode(
    particle_type: ParticleTypeRef,
    snbt: &str,
) -> Result<ParticleData, ParticleOptionsNbtError> {
    init_vanilla_registry();
    let Ok(options) = parse_snbt_compound(snbt) else {
        panic!("test SNBT should parse: {snbt}");
    };
    particle_type.read_nbt(&options)
}

fn missing(field: &'static str) -> Result<ParticleData, ParticleOptionsNbtError> {
    Err(ParticleOptionsNbtError::MissingField(field))
}

#[test]
fn simple_particles_ignore_any_options() {
    assert_eq!(decode(&FLAME, "{}"), Ok(ParticleData::simple(&FLAME)));
    assert_eq!(
        decode(&FLAME, "{color:1,anything:\"else\"}"),
        Ok(ParticleData::simple(&FLAME))
    );
}

#[test]
fn block_options_use_the_block_state_codec() {
    assert_eq!(
        decode(&BLOCK, "{block_state:\"minecraft:stone\"}"),
        Ok(ParticleData::new(
            &BLOCK,
            BlockParticleOption::new(vanilla_blocks::STONE.default_state())
        ))
    );
    let log = vanilla_blocks::OAK_LOG
        .default_state()
        .set_value(&BlockStateProperties::AXIS, Axis::X);
    assert_eq!(
        decode(
            &BLOCK_MARKER,
            "{block_state:{id:\"oak_log\",properties:{axis:\"x\"}}}"
        ),
        Ok(ParticleData::new(
            &BLOCK_MARKER,
            BlockParticleOption::new(log)
        ))
    );
    assert_eq!(
        decode(&BLOCK, "{block_state:\"minecraft:no_such_block\"}"),
        Err(ParticleOptionsNbtError::InvalidBlockState(
            BlockStateNbtError::UnknownBlock(Identifier::vanilla_static("no_such_block"))
        ))
    );
}

#[test]
fn color_options_accept_an_argb_int_or_four_floats() {
    assert_eq!(
        decode(&ENTITY_EFFECT, "{color:-1}"),
        Ok(ParticleData::new(
            &ENTITY_EFFECT,
            ColorParticleOption::new(ArgbColor::new(WHITE))
        ))
    );
    // Alpha is the fourth float: floor(0.5 * 255) = 0x7F.
    assert_eq!(
        decode(&ENTITY_EFFECT, "{color:[1.0f,0.0f,0.0f,0.5f]}"),
        Ok(ParticleData::new(
            &ENTITY_EFFECT,
            ColorParticleOption::new(ArgbColor::new(i32::from_be_bytes([0x7F, 0xFF, 0x00, 0x00])))
        ))
    );
    assert!(matches!(
        decode(&ENTITY_EFFECT, "{color:[1.0f,0.0f,0.0f]}"),
        Err(ParticleOptionsNbtError::InvalidField { field: "color", .. })
    ));
}

#[test]
fn dust_options_read_an_rgb_color_and_validate_scale() {
    // Float channels floor to bytes: 0.5 * 255 = 127.5 -> 0x7F, with opaque alpha.
    assert_eq!(
        decode(&DUST, "{color:[1.0f,0.5f,0.0f],scale:2.0f}"),
        Ok(ParticleData::new(
            &DUST,
            DustParticleOptions::new(
                RgbColor::new(i32::from_be_bytes([0xFF, 0xFF, 0x7F, 0x00])),
                2.0
            )
        ))
    );
    assert_eq!(
        decode(&DUST, "{color:16711680,scale:4}"),
        Ok(ParticleData::new(
            &DUST,
            DustParticleOptions::new(RgbColor::new(RED), 4.0)
        ))
    );
    assert_eq!(
        decode(&DUST, "{color:0,scale:4.5f}"),
        Err(ParticleOptionsNbtError::ScaleOutOfRange(4.5))
    );
    assert_eq!(
        decode(&DUST, "{color:0,scale:0.0f}"),
        Err(ParticleOptionsNbtError::ScaleOutOfRange(0.0))
    );
}

#[test]
fn dust_color_transition_reads_both_colors_and_scale() {
    assert_eq!(
        decode(
            &DUST_COLOR_TRANSITION,
            "{from_color:3790560,to_color:16711680,scale:1.0f}"
        ),
        Ok(ParticleData::new(
            &DUST_COLOR_TRANSITION,
            DustColorTransitionOptions::new(RgbColor::new(3_790_560), RgbColor::new(RED), 1.0)
        ))
    );
    assert_eq!(
        decode(
            &DUST_COLOR_TRANSITION,
            "{from_color:0,to_color:0,scale:-1.0f}"
        ),
        Err(ParticleOptionsNbtError::ScaleOutOfRange(-1.0))
    );
}

#[test]
fn geyser_options_require_positive_water_blocks() {
    assert_eq!(
        decode(&GEYSER, "{water_blocks:4}"),
        Ok(ParticleData::new(&GEYSER, GeyserParticleOptions::new(4)))
    );
    assert_eq!(
        decode(&GEYSER, "{water_blocks:0}"),
        Err(ParticleOptionsNbtError::NotPositive {
            field: "water_blocks",
            value: 0
        })
    );
    assert_eq!(
        decode(&GEYSER_BASE, "{water_blocks:7,burst_impulse_base:0.75f}"),
        Ok(ParticleData::new(
            &GEYSER_BASE,
            GeyserBaseParticleOptions::new(7, 0.75)
        ))
    );
    assert_eq!(
        decode(&GEYSER_BASE, "{water_blocks:-2,burst_impulse_base:0.75f}"),
        Err(ParticleOptionsNbtError::NotPositive {
            field: "water_blocks",
            value: -2
        })
    );
}

#[test]
fn power_defaults_when_absent_but_rejects_a_malformed_value() {
    assert_eq!(
        decode(&DRAGON_BREATH, "{}"),
        Ok(ParticleData::new(
            &DRAGON_BREATH,
            PowerParticleOption::new(1.0)
        ))
    );
    assert_eq!(
        decode(&DRAGON_BREATH, "{power:0.25f}"),
        Ok(ParticleData::new(
            &DRAGON_BREATH,
            PowerParticleOption::new(0.25)
        ))
    );
    assert!(matches!(
        decode(&DRAGON_BREATH, "{power:\"strong\"}"),
        Err(ParticleOptionsNbtError::InvalidField { field: "power", .. })
    ));
}

#[test]
fn spell_options_default_to_opaque_white_at_full_power() {
    assert_eq!(
        decode(&EFFECT, "{}"),
        Ok(ParticleData::new(
            &EFFECT,
            SpellParticleOption::new(RgbColor::new(WHITE), 1.0)
        ))
    );
    assert_eq!(
        decode(&EFFECT, "{color:16711680,power:0.5f}"),
        Ok(ParticleData::new(
            &EFFECT,
            SpellParticleOption::new(RgbColor::new(RED), 0.5)
        ))
    );
    assert!(matches!(
        decode(&EFFECT, "{color:\"red\"}"),
        Err(ParticleOptionsNbtError::InvalidField { field: "color", .. })
    ));
}

#[test]
fn item_options_use_the_item_stack_template_codec() {
    assert_eq!(
        decode(&ITEM, "{item:\"minecraft:stone\"}"),
        Ok(ParticleData::new(
            &ITEM,
            ItemParticleOption::new(ItemStackTemplate::new(&vanilla_items::STONE))
        ))
    );
    assert_eq!(
        decode(&ITEM, "{item:{id:\"minecraft:diamond\",count:3}}"),
        Ok(ParticleData::new(
            &ITEM,
            ItemParticleOption::new(ItemStackTemplate::with_count(&vanilla_items::DIAMOND, 3))
        ))
    );
    assert!(matches!(
        decode(&ITEM, "{item:\"minecraft:air\"}"),
        Err(ParticleOptionsNbtError::InvalidField { field: "item", .. })
    ));
}

#[test]
fn sculk_charge_and_shriek_read_their_scalar_fields() {
    assert_eq!(
        decode(&SCULK_CHARGE, "{roll:0.5f}"),
        Ok(ParticleData::new(
            &SCULK_CHARGE,
            SculkChargeParticleOptions::new(0.5)
        ))
    );
    // Codec.INT truncates floating-point tags.
    assert_eq!(
        decode(&SHRIEK, "{delay:12.9d}"),
        Ok(ParticleData::new(&SHRIEK, ShriekParticleOption::new(12)))
    );
}

#[test]
fn trail_options_read_a_vec3_target_and_positive_duration() {
    assert_eq!(
        decode(
            &TRAIL,
            "{target:[1.5d,-2.0d,3.0d],color:16711680,duration:40}"
        ),
        Ok(ParticleData::new(
            &TRAIL,
            TrailParticleOption::new(DVec3::new(1.5, -2.0, 3.0), RgbColor::new(RED), 40)
        ))
    );
    assert!(matches!(
        decode(&TRAIL, "{target:[1.5d,-2.0d],color:0,duration:40}"),
        Err(ParticleOptionsNbtError::InvalidField {
            field: "target",
            ..
        })
    ));
    assert_eq!(
        decode(&TRAIL, "{target:[0d,0d,0d],color:0,duration:0}"),
        Err(ParticleOptionsNbtError::NotPositive {
            field: "duration",
            value: 0
        })
    );
}

#[test]
fn vibration_destinations_must_be_block_position_sources() {
    let expected = Ok(ParticleData::new(
        &VIBRATION,
        VibrationParticleOption::new(
            PositionSource::new(
                &vanilla_position_source_types::BLOCK,
                BlockPositionSource::new(BlockPos::new(1, -2, 3)),
            ),
            20,
        ),
    ));
    assert_eq!(
        decode(
            &VIBRATION,
            "{destination:{type:\"minecraft:block\",pos:[I;1,-2,3]},arrival_in_ticks:20}"
        ),
        expected
    );
    assert_eq!(
        decode(
            &VIBRATION,
            "{destination:{type:\"block\",pos:[1,-2,3]},arrival_in_ticks:20}"
        ),
        expected
    );
    assert_eq!(
        decode(
            &VIBRATION,
            "{destination:{type:\"minecraft:entity\",source_entity:[I;0,0,0,1]},arrival_in_ticks:20}"
        ),
        Err(ParticleOptionsNbtError::UnsupportedPositionSource(
            Identifier::vanilla_static("entity")
        ))
    );
    assert!(matches!(
        decode(
            &VIBRATION,
            "{destination:{type:\"minecraft:block\",pos:[I;1,2]},arrival_in_ticks:20}"
        ),
        Err(ParticleOptionsNbtError::InvalidField { field: "pos", .. })
    ));
}

#[test]
fn required_fields_are_reported_when_absent() {
    for (particle_type, snbt, field) in [
        (&BLOCK, "{}", "block_state"),
        (&ENTITY_EFFECT, "{}", "color"),
        (&DUST, "{color:0}", "scale"),
        (
            &DUST_COLOR_TRANSITION,
            "{from_color:0,scale:1.0f}",
            "to_color",
        ),
        (&GEYSER, "{}", "water_blocks"),
        (&GEYSER_BASE, "{water_blocks:1}", "burst_impulse_base"),
        (&ITEM, "{}", "item"),
        (&SCULK_CHARGE, "{}", "roll"),
        (&SHRIEK, "{}", "delay"),
        (&TRAIL, "{target:[0d,0d,0d],color:0}", "duration"),
        (
            &VIBRATION,
            "{destination:{type:\"block\",pos:[I;0,0,0]}}",
            "arrival_in_ticks",
        ),
        (&VIBRATION, "{destination:{pos:[I;0,0,0]}}", "type"),
    ] {
        assert_eq!(
            decode(particle_type, snbt),
            missing(field),
            "{} {snbt}",
            particle_type.key
        );
    }
}
