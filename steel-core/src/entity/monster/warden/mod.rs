//! Vanilla warden helpers that exist without the warden mob itself.

mod anger;
mod spawn_tracker;

pub use anger::{AngerLevel, AngerManagement};
pub use spawn_tracker::WardenSpawnTracker;

use glam::DVec3;
use steel_registry::vanilla_mob_effects;

use crate::entity::mob_effect::add_effect_to_players_around;
use crate::entity::{Entity, MobEffectInstance};
use crate::world::World;

/// Ticks of darkness a warden or a responding shrieker gives.
const DARKNESS_DURATION: i32 = 260;
const DARKNESS_AMPLIFIER: i32 = 0;
/// A player keeps darkness that lasts longer than this instead of having it refreshed.
const DARKNESS_DISPLAY_LIMIT: i32 = 200;

/// Vanilla `Warden.applyDarknessAround`: darkens the survival players within
/// `darkness_radius` blocks of `position`.
pub fn apply_darkness_around(
    world: &World,
    position: DVec3,
    source: Option<&dyn Entity>,
    darkness_radius: i32,
) {
    let darkness = MobEffectInstance::with_duration(
        vanilla_mob_effects::DARKNESS,
        DARKNESS_DURATION,
        DARKNESS_AMPLIFIER,
    )
    .with_ambient(false)
    .with_visible(false)
    .with_show_icon(false);
    add_effect_to_players_around(
        world,
        source,
        position,
        f64::from(darkness_radius),
        &darkness,
        DARKNESS_DISPLAY_LIMIT,
    );
}
