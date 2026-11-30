use std::f32::consts::FRAC_PI_2;

use glam::DVec3;
use steel_math::fast_floor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_utils::{BlockPos, BlockStateId, Identifier};

use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::ai::goal::random_pos::{air_and_water_random_pos, land_random_pos};
use crate::fluid::FluidStateExt as _;
use crate::world::World;

const PANIC_MIN_DURATION: i32 = 100;
const PANIC_MAX_DURATION: i32 = 120;
const PANIC_DISTANCE_HORIZONTAL: i32 = 5;
const PANIC_DISTANCE_VERTICAL: i32 = 4;
/// Horizontal and vertical reach of the search for water to put out a fire.
const WATER_SEARCH_HORIZONTAL: i32 = 5;
const WATER_SEARCH_VERTICAL: i32 = 1;
/// Mobs whose rounded-up width is this need a 2x2 pool of water.
const WIDE_MOB_WIDTH: i32 = 2;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Runs to random nearby spots after taking panic-causing damage (vanilla `AnimalPanic`).
///
/// Vanilla picks the panic-causing damage types per body; every vanilla caller picks a
/// fixed tag, so Steel stores that tag.
pub struct AnimalPanic {
    speed_multiplier: f32,
    panic_causing_damage_types: Identifier,
    escape: PanicEscape,
}

/// Where a panicking mob runs to.
#[derive(Clone, Copy)]
enum PanicEscape {
    /// `LandRandomPos.getPos(mob, 5, 4)`.
    Land,
    /// `AirAndWaterRandomPos.getPos(mob, 5, 4, flyHeight, ...)` roughly ahead.
    AirAndWater { fly_height: i32 },
}

impl AnimalPanic {
    /// Panics at `speed_multiplier` for 100 to 120 ticks.
    #[must_use]
    pub fn new(speed_multiplier: f32) -> Behavior<Self> {
        Self::with_panic_causes(speed_multiplier, DamageTypeTag::PANIC_CAUSES)
    }

    /// Like [`Self::new`], panicking only from damage types in `panic_causing_damage_types`
    /// (vanilla's `AnimalPanic(speedMultiplier, panicCausingDamageTypes)`).
    #[must_use]
    pub fn with_panic_causes(
        speed_multiplier: f32,
        panic_causing_damage_types: Identifier,
    ) -> Behavior<Self> {
        Self::with_escape(
            speed_multiplier,
            panic_causing_damage_types,
            PanicEscape::Land,
        )
    }

    /// Like [`Self::new`], flying or swimming to spots `fly_height` blocks above the
    /// usual range (vanilla's `AnimalPanic(speedMultiplier, flyHeight)`).
    #[must_use]
    pub fn flying(speed_multiplier: f32, fly_height: i32) -> Behavior<Self> {
        Self::with_escape(
            speed_multiplier,
            DamageTypeTag::PANIC_CAUSES,
            PanicEscape::AirAndWater { fly_height },
        )
    }

    fn with_escape(
        speed_multiplier: f32,
        panic_causing_damage_types: Identifier,
        escape: PanicEscape,
    ) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::Registered),
                (memory::HURT_BY.key(), MemoryStatus::Registered),
            ],
            PANIC_MIN_DURATION,
            PANIC_MAX_DURATION,
            Self {
                speed_multiplier,
                panic_causing_damage_types,
                escape,
            },
        )
    }

    fn get_panic_pos<E: PathfinderMob>(&self, body: &E) -> Option<DVec3> {
        if body.is_on_fire()
            && let Some(water) = body
                .level()
                .and_then(|world| Self::look_for_water(&world, body))
        {
            return Some(water.get_bottom_center());
        }

        match self.escape {
            PanicEscape::Land => {
                land_random_pos(body, PANIC_DISTANCE_HORIZONTAL, PANIC_DISTANCE_VERTICAL)
            }
            PanicEscape::AirAndWater { fly_height } => {
                let view = body.old_view_vector();
                air_and_water_random_pos(
                    body,
                    PANIC_DISTANCE_HORIZONTAL,
                    PANIC_DISTANCE_VERTICAL,
                    fly_height,
                    view.x,
                    view.z,
                    f64::from(FRAC_PI_2),
                )
            }
        }
    }

    fn look_for_water<E: PathfinderMob>(world: &World, body: &E) -> Option<BlockPos> {
        let mob_position = body.block_position();
        let state = world.get_block_state(mob_position);
        if !BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(state, world, mob_position, BlockCollisionContext::empty())
            .is_empty()
        {
            return None;
        }

        let is_water_at = |pos: BlockPos| Self::is_water(world.get_block_state(pos));
        let wide = fast_floor(f64::from(body.base().dimensions().width).ceil()) == WIDE_MOB_WIDTH;
        mob_position
            .within_manhattan(
                WATER_SEARCH_HORIZONTAL,
                WATER_SEARCH_VERTICAL,
                WATER_SEARCH_HORIZONTAL,
            )
            .filter(|pos| is_water_at(*pos))
            .find(|pos| {
                !wide
                    || is_water_at(pos.south())
                        && is_water_at(pos.east())
                        && is_water_at(pos.south().east())
            })
    }

    fn is_water(state: BlockStateId) -> bool {
        state.get_fluid_state().is_water()
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for AnimalPanic {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let brain = ctx.brain();
        brain.is_memory_value(&memory::HURT_BY, |source| {
            source.is(&self.panic_causing_damage_types)
        }) || brain.has_memory_value(&memory::IS_PANICKING)
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, E>) -> bool {
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        brain.set_memory(&memory::IS_PANICKING, true);
        brain.erase_memory(&memory::WALK_TARGET);
        ctx.body.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.brain().erase_memory(&memory::IS_PANICKING);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        if !ctx.body.mob_base().navigation().lock().is_done() {
            return;
        }
        if let Some(panic_to) = self.get_panic_pos(ctx.body) {
            ctx.brain().set_memory(
                &memory::WALK_TARGET,
                WalkTarget::to_position(
                    panic_to,
                    self.speed_multiplier,
                    WALK_TARGET_CLOSE_ENOUGH_DIST,
                ),
            );
        }
    }
}
