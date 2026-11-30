use std::str::FromStr as _;

use steel_registry::biome::BiomeRef;
use steel_registry::dimension_type::{DimensionType, DimensionTypeRef};
use steel_registry::mob_spawn_settings::MobSpawnSettings;
use steel_registry::timeline::{Ease, KeyframeValue, TimelineRef, Track};
use steel_registry::{REGISTRY, RegistryExt as _, TaggedRegistryExt as _};
use steel_utils::Identifier;

use super::clock::WorldClockManager;

const SKY_LIGHT_LEVEL_ATTRIBUTE: &str = "minecraft:gameplay/sky_light_level";
const SUN_ANGLE_ATTRIBUTE: &str = "minecraft:visual/sun_angle";
const MONSTERS_BURN_ATTRIBUTE: &str = "minecraft:gameplay/monsters_burn";
const CAN_PILLAGER_PATROL_SPAWN_ATTRIBUTE: &str = "minecraft:gameplay/can_pillager_patrol_spawn";
const CREAKING_ACTIVE_ATTRIBUTE: &str = "minecraft:gameplay/creaking_active";
const BEES_STAY_IN_HIVE_ATTRIBUTE: &str = "minecraft:gameplay/bees_stay_in_hive";
/// Vanilla `AttributeType.ofNotInterpolated`'s `LerpFunction.ofStep(1.0F)` state-change
/// lerp: a weather layer only replaces a boolean once its level reaches this.
const BOOLEAN_WEATHER_STEP: f32 = 1.0;
const MOON_PHASE_ATTRIBUTE: &str = "minecraft:visual/moon_phase";
const SURFACE_SLIME_SPAWN_CHANCE_ATTRIBUTE: &str = "minecraft:gameplay/surface_slime_spawn_chance";
/// Vanilla `SURFACE_SLIME_SPAWN_CHANCE`'s default: no surface slimes.
const DEFAULT_SURFACE_SLIME_SPAWN_CHANCE: f32 = 0.0;
const CAT_WAKING_UP_GIFT_CHANCE_ATTRIBUTE: &str = "minecraft:gameplay/cat_waking_up_gift_chance";
/// Vanilla `CAT_WAKING_UP_GIFT_CHANCE`'s default: no gifts.
const DEFAULT_CAT_WAKING_UP_GIFT_CHANCE: f32 = 0.0;
/// Vanilla `DEFAULT_CREATURE_WORLD_GEN_SPAWN_PROBABILITY`.
const DEFAULT_CREATURE_WORLD_GEN_SPAWN_PROBABILITY: f32 = 0.1;
const CLOUD_COLOR_ATTRIBUTE: &str = "minecraft:visual/cloud_color";
const CLOUD_HEIGHT_ATTRIBUTE: &str = "minecraft:visual/cloud_height";
/// Vanilla `CLOUD_COLOR` defaults to transparent black: no clouds.
const DEFAULT_CLOUD_ALPHA: f32 = 0.0;
/// Vanilla `CLOUD_HEIGHT`'s default, in blocks.
const DEFAULT_CLOUD_HEIGHT: f32 = 192.33;
/// The alpha channel of a packed ARGB color.
const ARGB_ALPHA_SHIFT: u32 = 24;
const ARGB_CHANNEL_MAX: f32 = 255.0;
const DEFAULT_SKY_LIGHT_LEVEL: f32 = 15.0;
const DEFAULT_SUN_ANGLE: f32 = 0.0;
const MIN_SKY_LIGHT_LEVEL: f32 = 0.0;
const MAX_SKY_LIGHT_LEVEL: f32 = 15.0;
const RAIN_SKY_LIGHT_TARGET: f32 = 4.0;
const RAIN_SKY_LIGHT_ALPHA: f32 = 0.3125;
const THUNDER_SKY_LIGHT_TARGET: f32 = 4.0;
const THUNDER_SKY_LIGHT_ALPHA: f32 = 0.527_343_75;

#[must_use]
pub(super) fn sky_light_level(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    rain_level: f32,
    thunder_level: f32,
    can_have_weather: bool,
) -> f32 {
    let mut value = dimension_type
        .sky_light_level
        .unwrap_or(DEFAULT_SKY_LIGHT_LEVEL);
    value = apply_timeline_float_attribute(
        value,
        dimension_type,
        clock_manager,
        SKY_LIGHT_LEVEL_ATTRIBUTE,
    );
    if can_have_weather {
        value = apply_weather_sky_light_level(value, rain_level, thunder_level);
    }
    value.clamp(MIN_SKY_LIGHT_LEVEL, MAX_SKY_LIGHT_LEVEL)
}

#[must_use]
pub(super) fn sun_angle_degrees(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    apply_timeline_float_attribute(
        DEFAULT_SUN_ANGLE,
        dimension_type,
        clock_manager,
        SUN_ANGLE_ATTRIBUTE,
    )
}

/// The alpha of vanilla `CLOUD_COLOR`: the dimension's color, multiplied by its
/// timelines. Biomes set no cloud color in vanilla data.
#[must_use]
pub(super) fn cloud_alpha(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    let mut value = dimension_type
        .cloud_color
        .and_then(argb_alpha)
        .unwrap_or(DEFAULT_CLOUD_ALPHA);
    for_each_timeline(dimension_type, |timeline| {
        let Some(track) = timeline
            .tracks
            .iter()
            .find(|track| track.name == CLOUD_COLOR_ATTRIBUTE)
        else {
            return;
        };
        let Some(total_ticks) = clock_manager.total_ticks(timeline.clock) else {
            return;
        };
        let Some(sample) = sample_interpolated_track(
            track,
            timeline.period_ticks.map(i64::from),
            total_ticks,
            keyframe_alpha_value,
        ) else {
            return;
        };
        value = match track.modifier {
            Some("multiply") => value * sample,
            None => sample,
            _ => value,
        };
    });
    value
}

/// Vanilla `CLOUD_HEIGHT`: where the cloud layer starts, in blocks.
#[must_use]
pub(super) fn cloud_height(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    let value = dimension_type.cloud_height.unwrap_or(DEFAULT_CLOUD_HEIGHT);
    apply_timeline_float_attribute(value, dimension_type, clock_manager, CLOUD_HEIGHT_ATTRIBUTE)
}

/// The alpha of a vanilla `#AARRGGBB` color string.
fn argb_alpha(color: &str) -> Option<f32> {
    let argb = u32::from_str_radix(color.strip_prefix('#')?, 16).ok()?;
    Some((argb >> ARGB_ALPHA_SHIFT) as f32 / ARGB_CHANNEL_MAX)
}

fn keyframe_alpha_value(value: &KeyframeValue) -> Option<f32> {
    match value {
        KeyframeValue::String(color) => argb_alpha(color),
        _ => None,
    }
}

#[must_use]
pub(super) fn sky_darkening(sky_light_level: f32) -> u8 {
    (MAX_SKY_LIGHT_LEVEL - sky_light_level.clamp(MIN_SKY_LIGHT_LEVEL, MAX_SKY_LIGHT_LEVEL)) as u8
}

fn apply_timeline_float_attribute(
    mut value: f32,
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> f32 {
    for_each_timeline(dimension_type, |timeline| {
        value = apply_timeline_float_track(value, timeline, clock_manager, attribute);
    });
    value
}

/// Samples `MONSTERS_BURN`: false by default, enabled by the overworld day timeline.
#[must_use]
pub(super) fn monsters_burn(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> bool {
    timeline_bool_attribute(dimension_type, clock_manager, MONSTERS_BURN_ATTRIBUTE)
}

/// Samples `CREAKING_ACTIVE`: false by default, enabled at night by the overworld day timeline.
#[must_use]
pub(super) fn creaking_active(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> bool {
    timeline_bool_attribute(dimension_type, clock_manager, CREAKING_ACTIVE_ATTRIBUTE)
}

/// Samples `BEES_STAY_IN_HIVE`: false by default, set at night by the overworld day
/// timeline and in full rain or thunder by the weather layer.
///
/// `rain_level` and `thunder_level` are the world's raw levels; the thunder level the
/// weather layer reads is vanilla `getThunderLevel`, scaled by the rain level.
#[must_use]
pub(super) fn bees_stay_in_hive(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    rain_level: f32,
    thunder_level: f32,
    can_have_weather: bool,
) -> bool {
    let mut value =
        timeline_bool_attribute(dimension_type, clock_manager, BEES_STAY_IN_HIVE_ATTRIBUTE);
    if can_have_weather {
        let thunder_level = thunder_level * rain_level;
        let rain_level = rain_level - thunder_level;
        // Vanilla `WeatherAttributes.RAIN` and `THUNDER` both set the attribute, through
        // the boolean type's state-change step at a level of one.
        if rain_level >= BOOLEAN_WEATHER_STEP || thunder_level >= BOOLEAN_WEATHER_STEP {
            value = true;
        }
    }
    value
}

/// Samples `CAN_PILLAGER_PATROL_SPAWN` from `biome_value` (the biome's override or the
/// attribute default): the overworld's early-game timeline holds patrols back for the
/// first five days.
#[must_use]
pub(super) fn can_pillager_patrol_spawn(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    biome_value: bool,
) -> bool {
    let mut value = biome_value;
    for_each_timeline(dimension_type, |timeline| {
        value = apply_timeline_bool_track(
            value,
            timeline,
            clock_manager,
            CAN_PILLAGER_PATROL_SPAWN_ATTRIBUTE,
        );
    });
    value
}

/// Samples a boolean attribute that defaults to false and only timelines set.
fn timeline_bool_attribute(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> bool {
    let mut value = false;
    for_each_timeline(dimension_type, |timeline| {
        value = apply_timeline_bool_track(value, timeline, clock_manager, attribute);
    });
    value
}

/// Samples an activity-valued attribute such as `minecraft:gameplay/villager_activity`:
/// the last timeline track's step value, or `None` where no timeline sets it.
#[must_use]
pub(super) fn timeline_string_attribute(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> Option<&'static str> {
    let mut value = None;
    for_each_timeline(dimension_type, |timeline| {
        let Some(track) = timeline.tracks.iter().find(|track| track.name == attribute) else {
            return;
        };
        let Some(total_ticks) = clock_manager.total_ticks(timeline.clock) else {
            return;
        };
        if track.modifier.is_some() {
            return;
        }
        if let Some(sample) =
            sample_string_track(track, timeline.period_ticks.map(i64::from), total_ticks)
        {
            value = Some(sample);
        }
    });
    value
}

/// Samples `SURFACE_SLIME_SPAWN_CHANCE`: zero by default, raised by the overworld moon
/// timeline to half the moon's brightness.
#[must_use]
pub(super) fn surface_slime_spawn_chance(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    apply_timeline_float_attribute(
        DEFAULT_SURFACE_SLIME_SPAWN_CHANCE,
        dimension_type,
        clock_manager,
        SURFACE_SLIME_SPAWN_CHANCE_ATTRIBUTE,
    )
}

/// Samples `CAT_WAKING_UP_GIFT_CHANCE`: zero by default, raised around dawn by the
/// overworld day timeline. Biomes set no gift chance in vanilla data.
#[must_use]
pub(super) fn cat_waking_up_gift_chance(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    apply_timeline_float_attribute(
        DEFAULT_CAT_WAKING_UP_GIFT_CHANCE,
        dimension_type,
        clock_manager,
        CAT_WAKING_UP_GIFT_CHANCE_ATTRIBUTE,
    )
}

/// Samples `NATURAL_MOB_SPAWNS` from the biome at a position: the biome's own settings,
/// since no vanilla dimension type or timeline sets the attribute.
#[must_use]
pub(super) fn natural_mob_spawns(biome: Option<BiomeRef>) -> &'static MobSpawnSettings {
    biome.map_or_else(MobSpawnSettings::empty, |biome| &biome.natural_mob_spawns)
}

/// Samples `CREATURE_WORLD_GEN_SPAWN_PROBABILITY` from the biome at a position.
#[must_use]
pub(super) fn creature_world_gen_spawn_probability(biome: Option<BiomeRef>) -> f32 {
    biome
        .and_then(|biome| biome.creature_world_gen_spawn_probability)
        .unwrap_or(DEFAULT_CREATURE_WORLD_GEN_SPAWN_PROBABILITY)
}

/// `minecraft:visual/moon_phase`; `FullMoon` is the vanilla attribute default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MoonPhase {
    #[default]
    FullMoon,
    WaningGibbous,
    ThirdQuarter,
    WaningCrescent,
    NewMoon,
    WaxingCrescent,
    FirstQuarter,
    WaxingGibbous,
}

impl MoonPhase {
    const fn index(self) -> usize {
        self as usize
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "full_moon" => Some(Self::FullMoon),
            "waning_gibbous" => Some(Self::WaningGibbous),
            "third_quarter" => Some(Self::ThirdQuarter),
            "waning_crescent" => Some(Self::WaningCrescent),
            "new_moon" => Some(Self::NewMoon),
            "waxing_crescent" => Some(Self::WaxingCrescent),
            "first_quarter" => Some(Self::FirstQuarter),
            "waxing_gibbous" => Some(Self::WaxingGibbous),
            _ => None,
        }
    }
}

/// Returns the vanilla moon brightness for this dimension at the current clock time.
#[must_use]
pub(super) fn moon_brightness(
    dimension_type: DimensionTypeRef,
    clock_manager: &WorldClockManager,
) -> f32 {
    DimensionType::MOON_BRIGHTNESS_PER_PHASE[moon_phase(dimension_type, clock_manager).index()]
}

fn moon_phase(dimension_type: DimensionTypeRef, clock_manager: &WorldClockManager) -> MoonPhase {
    let mut value = MoonPhase::default();
    for_each_timeline(dimension_type, |timeline| {
        value =
            apply_timeline_moon_phase_track(value, timeline, clock_manager, MOON_PHASE_ATTRIBUTE);
    });
    value
}

fn for_each_timeline(dimension_type: DimensionTypeRef, mut visit: impl FnMut(TimelineRef)) {
    let Some(timelines) = dimension_type.timelines else {
        return;
    };
    if let Some(tag) = timelines.strip_prefix('#') {
        let Ok(tag) = Identifier::from_str(tag) else {
            return;
        };
        for timeline in REGISTRY.timelines.iter_tag(&tag) {
            visit(timeline);
        }
        return;
    }

    let Ok(key) = Identifier::from_str(timelines) else {
        return;
    };
    if let Some(timeline) = REGISTRY.timelines.by_key(&key) {
        visit(timeline);
    }
}

fn apply_timeline_bool_track(
    value: bool,
    timeline: TimelineRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> bool {
    let Some(track) = timeline.tracks.iter().find(|track| track.name == attribute) else {
        return value;
    };
    let Some(total_ticks) = clock_manager.total_ticks(timeline.clock) else {
        return value;
    };
    let Some(sample) = sample_bool_track(track, timeline.period_ticks.map(i64::from), total_ticks)
    else {
        return value;
    };
    match track.modifier {
        Some("or") => value || sample,
        Some("and") => value && sample,
        None => sample,
        _ => value,
    }
}

fn apply_timeline_moon_phase_track(
    value: MoonPhase,
    timeline: TimelineRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> MoonPhase {
    let Some(track) = timeline.tracks.iter().find(|track| track.name == attribute) else {
        return value;
    };
    let Some(total_ticks) = clock_manager.total_ticks(timeline.clock) else {
        return value;
    };
    let Some(sample) =
        sample_string_track(track, timeline.period_ticks.map(i64::from), total_ticks)
    else {
        return value;
    };
    if track.modifier.is_some() {
        return value;
    }
    MoonPhase::from_name(sample).unwrap_or(value)
}

/// Step tracks hold the segment start until the next keyframe,
/// ignoring easing, as with vanilla's non-interpolated attribute types.
fn sample_step_track<T: Copy>(
    track: &Track,
    period_ticks: Option<i64>,
    ticks: i64,
    keyframe_value: impl Fn(&KeyframeValue) -> Option<T>,
) -> Option<T> {
    let keyframes = track.keyframes;
    match keyframes.len() {
        0 => return None,
        1 => return keyframe_value(&keyframes[0].value),
        _ => {}
    }

    let sample_ticks = period_ticks.map_or(ticks, |period| ticks.rem_euclid(period));
    let first = &keyframes[0];
    let last = &keyframes[keyframes.len() - 1];

    if let Some(period) = period_ticks
        && sample_ticks < first.ticks
    {
        return step_segment(
            last.ticks - period,
            &last.value,
            first.ticks,
            &first.value,
            sample_ticks,
            &keyframe_value,
        );
    }

    for segment in keyframes.windows(2) {
        let from = &segment[0];
        let to = &segment[1];
        if sample_ticks < to.ticks {
            return step_segment(
                from.ticks,
                &from.value,
                to.ticks,
                &to.value,
                sample_ticks,
                &keyframe_value,
            );
        }
    }

    if let Some(period) = period_ticks {
        return step_segment(
            last.ticks,
            &last.value,
            first.ticks + period,
            &first.value,
            sample_ticks,
            &keyframe_value,
        );
    }

    keyframe_value(&last.value)
}

fn step_segment<T: Copy>(
    from_ticks: i64,
    from_value: &KeyframeValue,
    to_ticks: i64,
    to_value: &KeyframeValue,
    sample_ticks: i64,
    keyframe_value: &impl Fn(&KeyframeValue) -> Option<T>,
) -> Option<T> {
    let from = keyframe_value(from_value)?;
    let to = keyframe_value(to_value)?;
    if sample_ticks <= from_ticks {
        return Some(from);
    }
    if sample_ticks >= to_ticks {
        return Some(to);
    }
    Some(from)
}

fn sample_bool_track(track: &Track, period_ticks: Option<i64>, ticks: i64) -> Option<bool> {
    sample_step_track(track, period_ticks, ticks, keyframe_bool_value)
}

fn sample_string_track(
    track: &Track,
    period_ticks: Option<i64>,
    ticks: i64,
) -> Option<&'static str> {
    sample_step_track(track, period_ticks, ticks, keyframe_string_value)
}

fn apply_timeline_float_track(
    value: f32,
    timeline: TimelineRef,
    clock_manager: &WorldClockManager,
    attribute: &str,
) -> f32 {
    let Some(track) = timeline.tracks.iter().find(|track| track.name == attribute) else {
        return value;
    };
    let Some(total_ticks) = clock_manager.total_ticks(timeline.clock) else {
        return value;
    };
    let Some(sample) = sample_float_track(track, timeline.period_ticks.map(i64::from), total_ticks)
    else {
        return value;
    };
    match track.modifier {
        Some("multiply") => value * sample,
        Some("maximum") => value.max(sample),
        None => sample,
        _ => value,
    }
}

fn sample_float_track(track: &Track, period_ticks: Option<i64>, ticks: i64) -> Option<f32> {
    sample_interpolated_track(track, period_ticks, ticks, keyframe_float_value)
}

/// Samples a track whose keyframes `keyframe_value` reads as floats, interpolating
/// between them.
fn sample_interpolated_track(
    track: &Track,
    period_ticks: Option<i64>,
    ticks: i64,
    keyframe_value: impl Fn(&KeyframeValue) -> Option<f32>,
) -> Option<f32> {
    let keyframes = track.keyframes;
    match keyframes.len() {
        0 => return None,
        1 => return keyframe_value(&keyframes[0].value),
        _ => {}
    }

    let sample_ticks = period_ticks.map_or(ticks, |period| ticks.rem_euclid(period));
    let first = &keyframes[0];
    let last = &keyframes[keyframes.len() - 1];

    if let Some(period) = period_ticks
        && sample_ticks < first.ticks
    {
        return interpolate_float_segment(
            track,
            &keyframe_value,
            last.ticks - period,
            &last.value,
            first.ticks,
            &first.value,
            sample_ticks,
        );
    }

    for segment in keyframes.windows(2) {
        let from = &segment[0];
        let to = &segment[1];
        if sample_ticks < to.ticks {
            return interpolate_float_segment(
                track,
                &keyframe_value,
                from.ticks,
                &from.value,
                to.ticks,
                &to.value,
                sample_ticks,
            );
        }
    }

    if let Some(period) = period_ticks {
        return interpolate_float_segment(
            track,
            &keyframe_value,
            last.ticks,
            &last.value,
            first.ticks + period,
            &first.value,
            sample_ticks,
        );
    }

    keyframe_value(&last.value)
}

fn interpolate_float_segment(
    track: &Track,
    keyframe_value: &impl Fn(&KeyframeValue) -> Option<f32>,
    from_ticks: i64,
    from_value: &KeyframeValue,
    to_ticks: i64,
    to_value: &KeyframeValue,
    sample_ticks: i64,
) -> Option<f32> {
    let from = keyframe_value(from_value)?;
    let to = keyframe_value(to_value)?;
    if sample_ticks <= from_ticks {
        return Some(from);
    }
    if sample_ticks >= to_ticks {
        return Some(to);
    }

    let alpha = (sample_ticks - from_ticks) as f32 / (to_ticks - from_ticks) as f32;
    let eased_alpha = apply_easing(track.ease.as_ref(), alpha)?;
    Some(from + eased_alpha * (to - from))
}

fn apply_easing(ease: Option<&Ease>, alpha: f32) -> Option<f32> {
    match ease {
        None | Some(Ease::Named("linear")) => Some(alpha),
        Some(Ease::Named("constant")) => Some(0.0),
        Some(Ease::CubicBezier([x1, y1, x2, y2])) => Some(cubic_bezier(alpha, *x1, *y1, *x2, *y2)),
        Some(Ease::Named(_)) => None,
    }
}

fn cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x_curve = CubicCurve::from_controls(x1, x2);
    let y_curve = CubicCurve::from_controls(y1, y2);
    y_curve.sample(x_curve.solve_t(x))
}

#[derive(Clone, Copy)]
struct CubicCurve {
    a: f32,
    b: f32,
    c: f32,
}

impl CubicCurve {
    const ERROR_EPSILON: f32 = 1.0E-5;

    fn from_controls(first: f32, second: f32) -> Self {
        Self {
            a: (3.0 * first - 3.0 * second) + 1.0,
            b: -6.0 * first + 3.0 * second,
            c: 3.0 * first,
        }
    }

    fn sample(self, t: f32) -> f32 {
        ((self.a * t + self.b) * t + self.c) * t
    }

    fn sample_gradient(self, t: f32) -> f32 {
        (3.0 * self.a * t + 2.0 * self.b) * t + self.c
    }

    fn solve_t(self, x: f32) -> f32 {
        let mut t = x;
        for _ in 0..4 {
            let error = self.sample(t) - x;
            if error.abs() < Self::ERROR_EPSILON {
                return t;
            }
            let gradient = self.sample_gradient(t);
            if gradient < Self::ERROR_EPSILON {
                break;
            }
            t -= (error / gradient).clamp(-0.25, 0.25);
        }
        self.solve_t_bisect(x, t)
    }

    #[expect(
        clippy::manual_midpoint,
        reason = "evaluation order mirrors vanilla CubicBezier.solveTBisect float arithmetic"
    )]
    fn solve_t_bisect(self, x: f32, initial_t: f32) -> f32 {
        let mut lower = 0.0;
        let mut upper = 1.0;
        let mut t = initial_t;
        while lower < upper {
            let error = self.sample(t) - x;
            if error.abs() < Self::ERROR_EPSILON {
                return t;
            }
            if error < 0.0 {
                lower = t;
            } else {
                upper = t;
            }
            t = (upper + lower) / 2.0;
        }
        t
    }
}

const fn keyframe_float_value(value: &KeyframeValue) -> Option<f32> {
    match value {
        KeyframeValue::Float(value) => Some(*value),
        _ => None,
    }
}

const fn keyframe_bool_value(value: &KeyframeValue) -> Option<bool> {
    match value {
        KeyframeValue::Bool(value) => Some(*value),
        _ => None,
    }
}

const fn keyframe_string_value(value: &KeyframeValue) -> Option<&'static str> {
    match value {
        KeyframeValue::String(value) => Some(*value),
        _ => None,
    }
}

fn apply_weather_sky_light_level(mut value: f32, rain_level: f32, thunder_level: f32) -> f32 {
    let thunder_level = thunder_level.clamp(0.0, 1.0);
    let rain_level = (rain_level - thunder_level).clamp(0.0, 1.0);
    if rain_level > 0.0 {
        let rain_value = lerp(RAIN_SKY_LIGHT_ALPHA, value, RAIN_SKY_LIGHT_TARGET);
        value = lerp(rain_level, value, rain_value);
    }
    if thunder_level > 0.0 {
        let thunder_value = lerp(THUNDER_SKY_LIGHT_ALPHA, value, THUNDER_SKY_LIGHT_TARGET);
        value = lerp(thunder_level, value, thunder_value);
    }
    value
}

fn lerp(alpha: f32, from: f32, to: f32) -> f32 {
    from + alpha * (to - from)
}

#[cfg(test)]
mod tests {
    use steel_registry::init_vanilla_registry;
    use steel_registry::vanilla_dimension_types::{OVERWORLD, THE_NETHER};
    use steel_registry::vanilla_world_clocks;

    use super::*;

    const F32_CLOSE_EPSILON: f32 = 0.000_001;
    const OVERWORLD_WAKE_UP_TICKS: i64 = 0;
    const OVERWORLD_DAY_TICKS: i64 = 1_000;
    const OVERWORLD_NOON_TICKS: i64 = 6_000;
    const OVERWORLD_SUNSET_TICKS: i64 = 12_000;
    const OVERWORLD_SUNSET_INTERPOLATION_TICKS: i64 = 12_768;
    const OVERWORLD_MIDNIGHT_TICKS: i64 = 18_000;

    fn assert_f32_close(left: f32, right: f32) {
        assert!(
            (left - right).abs() < F32_CLOSE_EPSILON,
            "left={left}, right={right}"
        );
    }

    fn clock_manager_at(total_ticks: i64) -> WorldClockManager {
        let mut manager = WorldClockManager::new();
        assert_eq!(
            manager.set_total_ticks(&vanilla_world_clocks::OVERWORLD, total_ticks),
            Some(())
        );
        manager
    }

    #[test]
    fn overworld_sky_light_uses_generated_day_timeline() {
        init_vanilla_registry();

        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_DAY_TICKS),
                0.0,
                0.0,
                true,
            ),
            15.0,
        );
        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_NOON_TICKS),
                0.0,
                0.0,
                true,
            ),
            15.0,
        );
        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_MIDNIGHT_TICKS),
                0.0,
                0.0,
                true,
            ),
            4.0,
        );
    }

    #[test]
    fn overworld_sky_light_interpolates_sunset_from_generated_keyframes() {
        init_vanilla_registry();

        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_SUNSET_INTERPOLATION_TICKS),
                0.0,
                0.0,
                true,
            ),
            9.503_051,
        );
    }

    #[test]
    fn overworld_sun_angle_uses_vanilla_cubic_bezier_easing() {
        init_vanilla_registry();

        assert_f32_close(
            sun_angle_degrees(&OVERWORLD, &clock_manager_at(OVERWORLD_WAKE_UP_TICKS)),
            282.374_33,
        );
        assert_f32_close(
            sun_angle_degrees(&OVERWORLD, &clock_manager_at(OVERWORLD_SUNSET_TICKS)),
            77.625_66,
        );
        assert_f32_close(
            sun_angle_degrees(&OVERWORLD, &clock_manager_at(OVERWORLD_MIDNIGHT_TICKS)),
            180.0,
        );
    }

    #[test]
    fn sky_light_level_applies_vanilla_weather_alpha_layers() {
        init_vanilla_registry();

        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_NOON_TICKS),
                1.0,
                0.0,
                true,
            ),
            11.5625,
        );
        assert_f32_close(
            sky_light_level(
                &OVERWORLD,
                &clock_manager_at(OVERWORLD_NOON_TICKS),
                1.0,
                1.0,
                true,
            ),
            9.199_219,
        );
    }

    #[test]
    fn fixed_nether_sky_light_uses_dimension_attribute() {
        init_vanilla_registry();

        assert_f32_close(
            sky_light_level(
                &THE_NETHER,
                &clock_manager_at(OVERWORLD_NOON_TICKS),
                0.0,
                0.0,
                false,
            ),
            4.0,
        );
    }

    #[test]
    fn sky_darkening_matches_vanilla_integer_cast() {
        assert_eq!(sky_darkening(15.0), 0);
        assert_eq!(sky_darkening(11.5625), 3);
        assert_eq!(sky_darkening(4.0), 11);
    }

    #[test]
    fn monsters_burn_follows_the_generated_daylight_window() {
        init_vanilla_registry();

        // Daylight spans the period wrap: sunrise at 23460, sunset at 12542.
        for ticks in [0, 6_000, 12_000, 12_541, 23_460, 23_999] {
            assert!(
                monsters_burn(&OVERWORLD, &clock_manager_at(ticks)),
                "monsters_burn should hold at tick {ticks}"
            );
        }
        for ticks in [12_542, 18_000, 23_000, 23_459] {
            assert!(
                !monsters_burn(&OVERWORLD, &clock_manager_at(ticks)),
                "monsters_burn should be off at tick {ticks}"
            );
        }
    }

    #[test]
    fn monsters_burn_snaps_at_keyframes_instead_of_interpolating() {
        init_vanilla_registry();

        assert!(!monsters_burn(&OVERWORLD, &clock_manager_at(23_459)));
        assert!(monsters_burn(&OVERWORLD, &clock_manager_at(23_460)));
    }

    #[test]
    fn monsters_burn_is_off_in_dimensions_without_the_day_timeline() {
        init_vanilla_registry();

        assert!(!monsters_burn(&THE_NETHER, &clock_manager_at(6_000)));
    }

    #[test]
    fn bees_stay_in_hive_through_the_generated_night_window() {
        init_vanilla_registry();

        // The day timeline sends bees home at 12542 and out again at 23460.
        for ticks in [12_542, 18_000, 23_459] {
            assert!(
                bees_stay_in_hive(&OVERWORLD, &clock_manager_at(ticks), 0.0, 0.0, true),
                "bees should stay in at tick {ticks}"
            );
        }
        for ticks in [0, 6_000, 12_541, 23_460] {
            assert!(
                !bees_stay_in_hive(&OVERWORLD, &clock_manager_at(ticks), 0.0, 0.0, true),
                "bees should be out at tick {ticks}"
            );
        }
        assert!(!bees_stay_in_hive(
            &THE_NETHER,
            &clock_manager_at(18_000),
            0.0,
            0.0,
            false
        ));
    }

    #[test]
    fn bees_stay_in_hive_only_in_full_rain_or_thunder() {
        init_vanilla_registry();
        let noon = clock_manager_at(OVERWORLD_NOON_TICKS);

        // Vanilla's boolean weather layer steps at a level of one: rain still easing in
        // keeps bees out, and so does rain under thunder that is still easing in, since
        // the thunder share comes off the rain level.
        assert!(bees_stay_in_hive(&OVERWORLD, &noon, 1.0, 0.0, true));
        assert!(!bees_stay_in_hive(&OVERWORLD, &noon, 0.99, 0.0, true));
        assert!(bees_stay_in_hive(&OVERWORLD, &noon, 1.0, 1.0, true));
        assert!(!bees_stay_in_hive(&OVERWORLD, &noon, 1.0, 0.5, true));
        // Thunder counts only as far as it rains.
        assert!(!bees_stay_in_hive(&OVERWORLD, &noon, 0.5, 1.0, true));
        assert!(!bees_stay_in_hive(&OVERWORLD, &noon, 1.0, 1.0, false));
    }

    #[test]
    fn creaking_active_follows_the_generated_night_window() {
        init_vanilla_registry();

        // The day timeline turns creakings on at 12600 and off again at 23401.
        for ticks in [12_600, 18_000, 23_400] {
            assert!(
                creaking_active(&OVERWORLD, &clock_manager_at(ticks)),
                "creaking_active should hold at tick {ticks}"
            );
        }
        for ticks in [0, 6_000, 12_599, 23_401, 23_999] {
            assert!(
                !creaking_active(&OVERWORLD, &clock_manager_at(ticks)),
                "creaking_active should be off at tick {ticks}"
            );
        }
        assert!(!creaking_active(&THE_NETHER, &clock_manager_at(18_000)));
    }

    #[test]
    fn surface_slime_spawn_chance_is_half_the_moon_brightness_per_whole_day() {
        const DAY_TICKS: i64 = 24_000;
        const MOON_PHASES: i64 = 8;
        init_vanilla_registry();

        for phase in 0..MOON_PHASES {
            let expected = DimensionType::MOON_BRIGHTNESS_PER_PHASE[phase as usize] * 0.5;
            // The track holds each phase's value for the whole day instead of easing.
            for ticks in [phase * DAY_TICKS, phase * DAY_TICKS + DAY_TICKS - 1] {
                assert_f32_close(
                    surface_slime_spawn_chance(&OVERWORLD, &clock_manager_at(ticks)),
                    expected,
                );
            }
        }
        assert_f32_close(
            surface_slime_spawn_chance(&OVERWORLD, &clock_manager_at(MOON_PHASES * DAY_TICKS)),
            DimensionType::MOON_BRIGHTNESS_PER_PHASE[0] * 0.5,
        );
        assert_f32_close(
            surface_slime_spawn_chance(&THE_NETHER, &clock_manager_at(0)),
            0.0,
        );
    }

    #[test]
    fn cats_only_bring_gifts_waking_up_at_dawn() {
        const DAY_TICKS: i64 = 24_000;
        /// Vanilla `Timelines`' `CAT_WAKING_UP_GIFT_CHANCE` keyframes.
        const GIFT_START: i64 = 23_667;
        const GIFT_END: i64 = 362;
        init_vanilla_registry();

        assert_f32_close(
            cat_waking_up_gift_chance(&OVERWORLD, &clock_manager_at(GIFT_START)),
            0.7,
        );
        assert_f32_close(
            cat_waking_up_gift_chance(&OVERWORLD, &clock_manager_at(DAY_TICKS + GIFT_END - 1)),
            0.7,
        );
        assert_f32_close(
            cat_waking_up_gift_chance(&OVERWORLD, &clock_manager_at(GIFT_END + 1)),
            0.0,
        );
        assert_f32_close(
            cat_waking_up_gift_chance(&OVERWORLD, &clock_manager_at(DAY_TICKS / 2)),
            0.0,
        );
        assert_f32_close(
            cat_waking_up_gift_chance(&THE_NETHER, &clock_manager_at(GIFT_START)),
            0.0,
        );
    }
}
