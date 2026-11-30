use std::f32::consts::FRAC_PI_2;

use glam::DVec3;
use steel_math::vector::normalize;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::BlockPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, absent};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::ai::goal::random_pos::{
    air_and_water_random_pos, is_restricted_vec, land_random_pos, mob_restricted,
};

const MAX_XZ_DIST: i32 = 10;
const MAX_Y_DIST: i32 = 7;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;
/// Fly targets are picked this many blocks below the body on average.
const FLY_HEIGHT_OFFSET: i32 = -2;
/// Horizontal and vertical reach of each successive swim target, nearest first.
const SWIM_XY_DISTANCE_TIERS: [(i32, i32); 6] = [(1, 1), (3, 3), (5, 5), (6, 5), (7, 7), (10, 7)];

/// Wanders to random positions (vanilla `RandomStroll`).
pub struct RandomStroll;

impl RandomStroll {
    /// Vanilla `RandomStroll.stroll(speedModifier)`: strolls on land, also from water.
    pub fn stroll<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        Self::stroll_from_water(speed_modifier, true)
    }

    /// Vanilla `RandomStroll.stroll(speedModifier, maxHorizontalDistance,
    /// maxVerticalDistance)`: strolls to land positions within the given reach.
    pub fn stroll_within<E: PathfinderMob>(
        speed_modifier: f32,
        max_horizontal_distance: i32,
        max_vertical_distance: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                let target = land_random_pos(
                    ctx.body,
                    max_horizontal_distance,
                    max_vertical_distance,
                )
                .map(|position| {
                    WalkTarget::to_position(position, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST)
                });
                walk_target.set_or_erase(ctx.brain(), target);
                true
            },
        )
    }

    /// Strolls on land; while in water only if `may_stroll_from_water`.
    pub fn stroll_from_water<E: PathfinderMob>(
        speed_modifier: f32,
        may_stroll_from_water: bool,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                if !may_stroll_from_water && ctx.body.is_in_water() {
                    return false;
                }

                let target = land_random_pos(ctx.body, MAX_XZ_DIST, MAX_Y_DIST).map(|position| {
                    WalkTarget::to_position(position, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST)
                });
                walk_target.set_or_erase(ctx.brain(), target);
                true
            },
        )
    }

    /// Vanilla `RandomStroll.fly`: flies to a random spot roughly ahead, a little below
    /// the body's height.
    pub fn fly<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                let target = Self::get_target_fly_pos(ctx.body).map(|position| {
                    WalkTarget::to_position(position, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST)
                });
                walk_target.set_or_erase(ctx.brain(), target);
                true
            },
        )
    }

    /// Vanilla `getTargetFlyPos`: wanders within a quarter turn of where the body looked
    /// last tick.
    fn get_target_fly_pos<E: PathfinderMob>(body: &E) -> Option<DVec3> {
        let wander_direction = body.old_view_vector();
        air_and_water_random_pos(
            body,
            MAX_XZ_DIST,
            MAX_Y_DIST,
            FLY_HEIGHT_OFFSET,
            wander_direction.x,
            wander_direction.z,
            f64::from(FRAC_PI_2),
        )
    }

    /// Vanilla `RandomStroll.swim`: while in water, swims to ever farther random spots
    /// that stay in fluid.
    pub fn swim<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                if !ctx.body.is_in_water() {
                    return false;
                }

                let target = Self::get_target_swim_pos(ctx.body).map(|position| {
                    WalkTarget::to_position(position, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST)
                });
                walk_target.set_or_erase(ctx.brain(), target);
                true
            },
        )
    }

    fn get_target_swim_pos<E: PathfinderMob>(body: &E) -> Option<DVec3> {
        let world = body.level()?;
        let mut fallback: Option<DVec3> = None;
        let mut target = None;
        for (horizontal, vertical) in SWIM_XY_DISTANCE_TIERS {
            target = match fallback {
                None => BehaviorUtils::get_random_swimmable_pos(body, horizontal, vertical),
                Some(fallback) => {
                    let direction = normalize(fallback - body.position());
                    Some(
                        body.position()
                            + direction
                                * DVec3::new(
                                    f64::from(horizontal),
                                    f64::from(vertical),
                                    f64::from(horizontal),
                                ),
                    )
                }
            };

            let restrict = mob_restricted(body, f64::from(horizontal));
            let Some(position) = target else {
                return fallback;
            };
            if world
                .get_block_state(BlockPos::containing(position.x, position.y, position.z))
                .get_fluid_state()
                .is_empty()
                || is_restricted_vec(restrict, body, position)
            {
                return fallback;
            }
            fallback = target;
        }
        target
    }
}
