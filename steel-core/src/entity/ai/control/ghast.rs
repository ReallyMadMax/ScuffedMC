//! Vanilla `Ghast.GhastMoveControl` and the `Ghast` static helpers that ghast-like
//! mobs share.

use std::sync::Arc;

use glam::DVec3;
use steel_math::{RAD_TO_DEG, trig, vector::normalize};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_attributes;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_utils::{BlockPos, WorldAabb};

use super::MoveControlOperation;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::block_effects::{
    collided_with_shape_moving_from, for_each_block_intersected_between,
};
use crate::entity::{Mob, collided_with_fluid};
use crate::world::World;

/// Extra ticks, exclusive, added on top of [`MIN_FLOAT_DURATION`] between pushes.
const FLOAT_DURATION_SPREAD: i32 = 5;
/// Fewest ticks between two pushes towards the wanted position.
const MIN_FLOAT_DURATION: i32 = 2;
/// Each push is this many times the flying speed.
const PUSH_SPEED_SCALE: f64 = 5.0 / 3.0;
/// Careful ghasts keep this many blocks around the destination box clear.
const CAREFUL_CLEARANCE: f64 = 1.0;
/// Ghasts with a target only face it within this many blocks, squared.
const FACE_TARGET_MAX_DISTANCE_SQR: f64 = 4096.0;

/// Drifts towards the wanted position in pushes a few ticks apart, waiting once the
/// way is blocked (vanilla `Ghast.GhastMoveControl`).
///
/// Unlike the default move control it keeps moving towards the same wanted position
/// until it is changed or blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhastMoveControl {
    float_duration: i32,
    careful: bool,
}

impl GhastMoveControl {
    /// A careful control also refuses destinations near blocks a happy ghast avoids,
    /// and never paths through fluids it is not already in.
    #[must_use]
    pub const fn new(careful: bool) -> Self {
        Self {
            float_duration: 0,
            careful,
        }
    }

    /// Runs one control tick for `mob`; `should_be_stopped` halts it in place first.
    pub fn tick<M: Mob + ?Sized>(&mut self, mob: &M, should_be_stopped: bool) {
        if should_be_stopped {
            mob.mob_base().controls().lock().move_control.set_wait();
            mob.stop_in_place();
        }

        let move_control = mob.mob_base().controls().lock().move_control;
        if move_control.operation() != MoveControlOperation::MoveTo {
            return;
        }

        let float_duration = self.float_duration;
        self.float_duration -= 1;
        if float_duration > 0 {
            return;
        }

        self.float_duration += rand::random_range(0..FLOAT_DURATION_SPREAD) + MIN_FLOAT_DURATION;
        let travel = move_control.wanted_position() - mob.position();
        if self.can_reach(mob, travel) {
            let flying_speed = mob
                .attributes()
                .lock()
                .required_value(vanilla_attributes::FLYING_SPEED);
            mob.set_velocity(
                mob.velocity() + normalize(travel) * (flying_speed * PUSH_SPEED_SCALE),
            );
        } else {
            mob.mob_base().controls().lock().move_control.set_wait();
        }
    }

    /// Whether `mob` can move by `travel` without hitting anything in the way.
    fn can_reach<M: Mob + ?Sized>(self, mob: &M, travel: DVec3) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let aabb = mob.bounding_box();
        let aabb_at_destination = aabb.translate(travel);
        if self.careful {
            let clearance = aabb_at_destination.inflate(CAREFUL_CLEARANCE);
            let min = BlockPos::containing(clearance.min_x(), clearance.min_y(), clearance.min_z());
            let max = BlockPos::containing(clearance.max_x(), clearance.max_y(), clearance.max_z());
            for pos in BlockPos::between_closed(min, max) {
                if !self.block_traversal_possible(mob, &world, None, pos, false, false) {
                    return false;
                }
            }
        }

        let is_in_water = mob.is_in_water();
        let is_in_lava = mob.is_in_lava();
        let start = mob.position();
        let end = start + travel;
        for_each_block_intersected_between(start, end, aabb_at_destination, |pos, _| {
            aabb.intersects(block_aabb(pos))
                || self.block_traversal_possible(
                    mob,
                    &world,
                    Some((start, end)),
                    pos,
                    is_in_water,
                    is_in_lava,
                )
        })
        .is_some()
    }

    /// Whether `mob` may pass through `pos`; with a `segment` the precise sweep from
    /// its start to its end decides, otherwise any collision does.
    fn block_traversal_possible<M: Mob + ?Sized>(
        self,
        mob: &M,
        world: &Arc<World>,
        segment: Option<(DVec3, DVec3)>,
        pos: BlockPos,
        can_path_through_water: bool,
        can_path_through_lava: bool,
    ) -> bool {
        let state = world.get_block_state(pos);
        if state.is_air() {
            return true;
        }

        let shape = BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(state, world.as_ref(), pos, BlockCollisionContext::empty());
        let path_no_collisions = match segment {
            Some((start, end)) => !collided_with_shape_moving_from(
                mob.make_bounding_box_at(start),
                start,
                end,
                pos,
                shape,
            ),
            None => shape.is_empty(),
        };
        if !self.careful {
            return path_no_collisions;
        }

        if state.get_block().has_tag(&BlockTag::HAPPY_GHAST_AVOIDS) {
            return false;
        }

        let fluid_state = state.get_fluid_state();
        if !fluid_state.is_empty()
            && segment.is_none_or(|(start, end)| {
                collided_with_fluid(
                    world,
                    fluid_state,
                    pos,
                    start,
                    end,
                    mob.as_entity_event_source(),
                )
            })
        {
            if fluid_state.fluid_id.has_tag(&FluidTag::WATER) {
                return can_path_through_water;
            }
            if fluid_state.fluid_id.has_tag(&FluidTag::LAVA) {
                return can_path_through_lava;
            }
        }

        path_no_collisions
    }
}

/// The unit box of block `pos`.
fn block_aabb(pos: BlockPos) -> WorldAabb {
    WorldAabb::new(
        f64::from(pos.x()),
        f64::from(pos.y()),
        f64::from(pos.z()),
        f64::from(pos.x() + 1),
        f64::from(pos.y() + 1),
        f64::from(pos.z() + 1),
    )
}

/// Turns a ghast to face where it drifts, or its target within 64 blocks
/// (vanilla `Ghast.faceMovementDirection`).
pub(crate) fn face_movement_direction<M: Mob + ?Sized>(mob: &M) {
    let facing = match mob.target() {
        None => Some(mob.velocity()),
        Some(target) if target.distance_to_sqr(mob.position()) < FACE_TARGET_MAX_DISTANCE_SQR => {
            Some(target.position() - mob.position())
        }
        Some(_) => None,
    };
    let Some(facing) = facing else {
        return;
    };
    let y_rot = -(trig::atan2(facing.x, facing.z) as f32) * RAD_TO_DEG;
    mob.base().set_y_rot(y_rot);
    mob.set_y_body_rot(y_rot);
}

#[cfg(test)]
mod tests;
