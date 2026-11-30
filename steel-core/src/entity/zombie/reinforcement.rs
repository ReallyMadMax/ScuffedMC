//! Vanilla `Zombie.hurtServer`'s reinforcement call: a zombie of the same type appears
//! 7 to 40 blocks away on each axis and joins the fight.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_attributes;
use steel_utils::BlockPos;
use steel_utils::Identifier;

use super::Zombie;
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{
    ENTITIES, Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, SpawnPlacements,
    aabb_contains_any_liquid,
};
use crate::world::{ServerLevelAccessor as _, World};

const REINFORCEMENT_CALLER_CHARGE_ID: Identifier =
    Identifier::vanilla_static("reinforcement_caller_charge");
const REINFORCEMENT_CALLEE_CHARGE_ID: Identifier =
    Identifier::vanilla_static("reinforcement_callee_charge");
/// Each reinforcement lowers the caller's and callee's reinforcement chance by this.
const REINFORCEMENT_CHARGE: f64 = 0.05_f32 as f64;
/// Vanilla `REINFORCEMENT_ATTEMPTS`.
const REINFORCEMENT_ATTEMPTS: i32 = 50;
/// Vanilla `REINFORCEMENT_RANGE_MIN`/`MAX`: blocks from the caller on each axis.
const REINFORCEMENT_RANGE_MIN: i32 = 7;
const REINFORCEMENT_RANGE_MAX: i32 = 40;
/// Reinforcements never appear this close to a living player.
const REINFORCEMENT_PLAYER_DISTANCE: f64 = 7.0;

/// Tries up to 50 positions for a reinforcement that targets `target`.
pub(super) fn try_call_reinforcement<Z: Zombie>(
    zombie: &Z,
    world: &Arc<World>,
    target: &SharedEntity,
) {
    let entity_type = zombie.entity_type();
    let position = zombie.position();
    let (x, y, z) = (
        position.x.floor() as i32,
        position.y.floor() as i32,
        position.z.floor() as i32,
    );
    let Some(reinforcement) = ENTITIES.create(entity_type, position, Arc::downgrade(world)) else {
        return;
    };
    let Some(reinforcement_mob) = reinforcement.as_mob() else {
        return;
    };
    let can_spawn_in_liquids = reinforcement
        .as_zombie()
        .is_some_and(Zombie::can_spawn_in_liquids);
    let offset = || {
        rand::random_range(REINFORCEMENT_RANGE_MIN..=REINFORCEMENT_RANGE_MAX)
            * rand::random_range(-1..=1)
    };
    let mut random = runtime_random();
    for _ in 0..REINFORCEMENT_ATTEMPTS {
        let (xt, yt, zt) = (x + offset(), y + offset(), z + offset());
        let spawn_pos = BlockPos::new(xt, yt, zt);
        if !SpawnPlacements::is_spawn_position_ok(entity_type, world, spawn_pos)
            || !SpawnPlacements::check_spawn_rules(
                entity_type,
                world,
                EntitySpawnReason::Reinforcement,
                spawn_pos,
                &mut random,
            )
        {
            continue;
        }
        let spawn_position = DVec3::new(f64::from(xt), f64::from(yt), f64::from(zt));
        reinforcement.set_position_local(spawn_position);
        let bounding_box = reinforcement.bounding_box();
        if has_nearby_alive_player(world, spawn_position, REINFORCEMENT_PLAYER_DISTANCE)
            || !world.is_unobstructed(reinforcement.as_ref())
            || !world.no_collision(bounding_box)
            || (!can_spawn_in_liquids && aabb_contains_any_liquid(world.as_ref(), bounding_box))
        {
            continue;
        }
        let _ = reinforcement_mob.set_target(Some(target));
        let difficulty = world.get_current_difficulty_at(reinforcement.block_position());
        let _ = reinforcement_mob.finalize_spawn(
            world,
            difficulty,
            EntitySpawnReason::Reinforcement,
            None,
        );
        let _ = world.add_fresh_entity_with_passengers(Arc::clone(&reinforcement));
        charge_reinforcement(zombie, reinforcement_mob);
        return;
    }
}

/// Lowers the caller's and the new reinforcement's chance to call more.
fn charge_reinforcement<Z: Zombie>(caller: &Z, reinforcement: &dyn Mob) {
    let mut attributes = caller.attributes().lock();
    let existing = attributes
        .get_modifier_value(
            vanilla_attributes::SPAWN_REINFORCEMENTS,
            &REINFORCEMENT_CALLER_CHARGE_ID,
        )
        .unwrap_or(0.0);
    attributes.set_modifier(
        vanilla_attributes::SPAWN_REINFORCEMENTS,
        AttributeModifier {
            id: REINFORCEMENT_CALLER_CHARGE_ID,
            amount: existing - REINFORCEMENT_CHARGE,
            operation: AttributeModifierOperation::AddValue,
        },
        true,
    );
    drop(attributes);
    reinforcement.attributes().lock().add_modifier(
        vanilla_attributes::SPAWN_REINFORCEMENTS,
        AttributeModifier {
            id: REINFORCEMENT_CALLEE_CHARGE_ID,
            amount: -REINFORCEMENT_CHARGE,
            operation: AttributeModifierOperation::AddValue,
        },
        true,
    );
}

/// Vanilla `EntityGetter.hasNearbyAlivePlayer`.
fn has_nearby_alive_player(world: &World, position: DVec3, range: f64) -> bool {
    let mut found = false;
    world.players.iter_players(|_, player| {
        if !player.is_spectator()
            && LivingEntity::is_alive(player.as_ref())
            && player.position().distance_squared(position) < range * range
        {
            found = true;
            return false;
        }
        true
    });
    found
}
