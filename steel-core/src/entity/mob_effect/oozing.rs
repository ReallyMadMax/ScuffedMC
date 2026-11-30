//! `OozingMobEffect` behavior.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;
use steel_registry::vanilla_game_rules::MAX_ENTITY_CRAMMING;

use super::MobEffectBehavior;
use crate::entity::{
    EntitySpawnError, LivingEntity, RemovalReason, add_spawned_entity, create_entity_instance,
};
use crate::world::World;

/// Vanilla `OozingMobEffect.SLIME_SIZE`.
const SLIME_SIZE: i32 = 2;
/// Vanilla `MobEffects.OOZING`'s `spawnedCount`: always two slimes.
const SPAWNED_COUNT: i32 = 2;
/// Vanilla `RADIUS_TO_CHECK_SLIMES`: slimes this close to the mob's box count towards the
/// cramming limit.
const RADIUS_TO_CHECK_SLIMES: f64 = 2.0;
/// The slimes spawn this far above the mob.
const SPAWN_Y_OFFSET: f64 = 0.5;
const FULL_TURN_DEGREES: f32 = 360.0;

/// Oozing mob effect behavior: a mob killed while oozing leaves slimes behind, as many as
/// the `maxEntityCramming` game rule still allows around it.
pub struct OozingBehavior;

impl OozingBehavior {
    /// Vanilla `numberOfSlimesToSpawn`. A limit below one turns cramming off; otherwise
    /// `nearby_slimes` counts the slimes already around, up to the limit it is passed.
    fn number_of_slimes_to_spawn(
        max_entity_cramming: i32,
        nearby_slimes: impl FnOnce(i32) -> i32,
        number_requested: i32,
    ) -> i32 {
        if max_entity_cramming < 1 {
            return number_requested;
        }
        (max_entity_cramming - nearby_slimes(max_entity_cramming))
            .max(0)
            .min(number_requested)
    }

    /// The slimes other than `mob` within [`RADIUS_TO_CHECK_SLIMES`] of its box, at most
    /// `max_results` of them.
    fn nearby_slimes(world: &World, mob: &dyn LivingEntity, max_results: i32) -> i32 {
        let mob_id = mob.id();
        let slimes = world.get_entities_in_aabb_matching(
            &mob.bounding_box().inflate(RADIUS_TO_CHECK_SLIMES),
            |entity| entity.entity_type() == &vanilla_entities::SLIME && entity.id() != mob_id,
        );
        i32::try_from(slimes.len()).map_or(max_results, |count| count.min(max_results))
    }

    fn spawn_slime_offspring(world: &Arc<World>, position: DVec3) {
        let slime = match create_entity_instance(world, &vanilla_entities::SLIME, position) {
            Ok(slime) => slime,
            Err(EntitySpawnError::Peaceful) => return,
            Err(error) => {
                log::warn!("Failed to create an oozing slime at {position:?}: {error:?}");
                return;
            }
        };
        let Some(cube_mob) = slime.as_cube_mob() else {
            log::error!("the slime factory created a non-cube mob");
            return;
        };
        cube_mob.set_size(SLIME_SIZE, true);
        slime.snap_to(position, rand::random::<f32>() * FULL_TURN_DEGREES, 0.0);
        if let Err(error) = add_spawned_entity(world, slime) {
            log::warn!("Failed to add an oozing slime at {position:?}: {error}");
        }
    }
}

impl MobEffectBehavior for OozingBehavior {
    fn on_mob_removed(
        &self,
        world: &Arc<World>,
        user: &dyn LivingEntity,
        _amplifier: i32,
        reason: RemovalReason,
    ) {
        if reason != RemovalReason::Killed {
            return;
        }
        let max_entity_cramming = world.get_game_rule(&MAX_ENTITY_CRAMMING);
        let count = Self::number_of_slimes_to_spawn(
            max_entity_cramming,
            |max_results| Self::nearby_slimes(world, user, max_results),
            SPAWNED_COUNT,
        );
        let position = user.position();
        let spawn_position = DVec3::new(position.x, position.y + SPAWN_Y_OFFSET, position.z);
        for _ in 0..count {
            Self::spawn_slime_offspring(world, spawn_position);
        }
    }
}
