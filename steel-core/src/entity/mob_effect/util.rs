//! Vanilla `MobEffectUtil` helpers.

use std::sync::Arc;

use glam::DVec3;

use crate::entity::{Entity, LivingEntity as _, MobEffectInstance};
use crate::player::Player;
use crate::world::World;

/// Vanilla `MobEffectUtil.addEffectToPlayersAround`: gives a copy of `effect_instance` to the
/// survival players within `radius` of `position` that are not allied with `source` and do
/// not already have a stronger instance lasting longer than `display_effect_limit` ticks.
///
/// Returns the players the effect was given to.
pub fn add_effect_to_players_around(
    world: &World,
    source: Option<&dyn Entity>,
    position: DVec3,
    radius: f64,
    effect_instance: &MobEffectInstance,
    display_effect_limit: i32,
) -> Vec<Arc<Player>> {
    let effect = effect_instance.effect();
    let mut players = Vec::new();
    world.players.iter_players(|_, player| {
        let affected = player.game_mode().is_survival()
            && source.is_none_or(|source| !source.is_allied_to(player.as_ref()))
            && position.distance_squared(player.position()) < radius * radius
            && player.mob_effect(effect).is_none_or(|active| {
                active.amplifier() < effect_instance.amplifier()
                    || active.ends_within(display_effect_limit - 1)
            });
        if affected {
            players.push(Arc::clone(player));
        }
        true
    });
    for player in &players {
        player.add_mob_effect_with_source(effect_instance.clone(), source);
    }
    players
}
