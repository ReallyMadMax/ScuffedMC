//! Vanilla `Turtle`'s own goals: breeding into an egg, heading home, laying the egg,
//! returning to the water, strolling the beach and travelling the sea.

use std::f64::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use glam::DVec3;
use steel_math::fast_floor;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::{sound_events, vanilla_blocks, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _};

use super::TurtleEntity;
use crate::behavior::blocks::TurtleEggBlock;
use crate::entity::ai::goal::random_pos::default_random_pos_towards;
use crate::entity::ai::goal::{
    BreedGoal, Goal, GoalControls, MoveToBlockGoal, RandomStrollGoal, reduced_tick_delay,
};
use crate::entity::animal::{IN_LOVE_TIME, PARENT_AGE_AFTER_BREEDING};
use crate::entity::{AgeableMob, Animal, Entity, Mob, PathfinderMob, SharedEntity};
use crate::world::game_event::GameEventContext;
use crate::world::{LevelReader, World};

/// Vanilla `TurtleGoHomeGoal`: a turtle without an egg heads home once in this many
/// goal ticks on average...
const GO_HOME_CHANCE: i32 = 700;
/// ...when farther than this from home.
const GO_HOME_DISTANCE: f64 = 64.0;
/// The trip home ends this close to home...
const HOME_REACHED_DISTANCE: f64 = 7.0;
/// ...or after this many ticks spent this close to home.
const CLOSE_TO_HOME_DISTANCE: f64 = 16.0;
const GO_HOME_GIVE_UP_TICKS: i32 = 600;
/// Each step home or along a trip heads this far, this far up or down, within this
/// angle of the direct line (vanilla `(float) (Math.PI / 10)`)...
const STEP_HORIZONTAL: i32 = 16;
const STEP_VERTICAL: i32 = 3;
const STEP_SPREAD: f64 = (PI / 10.0) as f32 as f64;
/// ...falling back to a shorter, wider step...
const FALLBACK_STEP_HORIZONTAL: i32 = 8;
const FALLBACK_STEP_VERTICAL: i32 = 7;
const WIDE_STEP_SPREAD: f64 = FRAC_PI_2 as f32 as f64;
/// ...and away from home preferring a step that lands in water.
const WATER_STEP_VERTICAL: i32 = 5;

/// Vanilla `TurtleGoToWaterGoal` looks for water this far away, starting a block below
/// the turtle...
const GO_TO_WATER_SEARCH_RANGE: i32 = 24;
const GO_TO_WATER_VERTICAL_SEARCH_START: i32 = -1;
/// ...gives up after this many ticks...
const GO_TO_WATER_GIVE_UP_TICKS: i32 = 1200;
/// ...and repaths this often.
const GO_TO_WATER_RECALCULATE_PATH_INTERVAL: i32 = 160;

/// Vanilla `TurtleLayEggGoal` looks for sand this far away...
const LAY_EGG_SEARCH_RANGE: i32 = 16;
/// ...while this close to home...
const LAY_EGG_HOME_DISTANCE: f64 = 9.0;
/// ...and digs for this many ticks before laying.
const LAY_EGG_DIG_TICKS: i32 = 200;
/// Vanilla's egg-laying sound.
const LAY_EGG_SOUND_VOLUME: f32 = 0.3;
const LAY_EGG_SOUND_PITCH_MIN: f32 = 0.9;
const LAY_EGG_SOUND_PITCH_SPREAD: f32 = 0.2;
/// A clutch holds one to this many eggs.
const MAX_CLUTCH: i32 = 4;

/// Vanilla `TurtleTravelGoal` heads up to this far away on each horizontal axis...
const TRAVEL_HORIZONTAL_REACH: i32 = 512;
/// ...and this far up or down, staying below sea level.
const TRAVEL_VERTICAL_REACH: i32 = 4;
/// Each step needs every chunk this close to it loaded.
const TRAVEL_LOADED_RADIUS: i32 = 34;

fn turtle(mob: &dyn PathfinderMob) -> Option<&TurtleEntity> {
    mob.downcast_ref::<TurtleEntity>()
}

/// A step towards `target` for the go-home and travel goals (vanilla
/// `DefaultRandomPos.getPosTowards` with the turtle's step reach), widening the spread when
/// the narrow step fails.
fn step_towards(turtle: &TurtleEntity, target: DVec3) -> Option<DVec3> {
    default_random_pos_towards(turtle, STEP_HORIZONTAL, STEP_VERTICAL, target, STEP_SPREAD).or_else(
        || {
            default_random_pos_towards(
                turtle,
                FALLBACK_STEP_HORIZONTAL,
                FALLBACK_STEP_VERTICAL,
                target,
                WIDE_STEP_SPREAD,
            )
        },
    )
}

/// The bottom center of `pos` (vanilla `Vec3.atBottomCenterOf`).
fn bottom_center(pos: BlockPos) -> DVec3 {
    let center = pos.get_center();
    DVec3::new(center.x, f64::from(pos.y()), center.z)
}

/// Vanilla `Turtle.TurtleBreedGoal`: breeding gives one parent an egg to lay at home
/// rather than spawning a baby.
pub(super) struct TurtleBreedGoal {
    inner: BreedGoal,
}

impl TurtleBreedGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: BreedGoal::with_breed(speed_modifier, Self::breed),
        }
    }

    /// Vanilla `TurtleBreedGoal.breed`: like `Animal.finalizeSpawnChildFromBreeding`
    /// without a child or love hearts, and this turtle takes the egg.
    fn breed(mob: &dyn PathfinderMob, world: &Arc<World>, partner: &dyn Animal) {
        let Some(turtle) = turtle(mob) else {
            return;
        };
        if turtle
            .love_cause_uuid()
            .or_else(|| partner.love_cause_uuid())
            .is_some()
        {
            // TODO: Award the animals-bred stat and advancement once those foundations exist.
        }
        turtle.set_has_egg(true);
        turtle.set_age(PARENT_AGE_AFTER_BREEDING);
        partner.set_age(PARENT_AGE_AFTER_BREEDING);
        turtle.reset_love();
        partner.reset_love();
        turtle.drop_breeding_experience(world);
    }
}

impl Goal for TurtleBreedGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && turtle(mob).is_some_and(|turtle| !turtle.has_egg())
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Turtle.TurtleGoHomeGoal`: heads back to the home beach to lay an egg, or now
/// and then when far away.
pub(super) struct TurtleGoHomeGoal {
    speed_modifier: f64,
    stuck: bool,
    close_to_home_try_ticks: i32,
}

impl TurtleGoHomeGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            stuck: false,
            close_to_home_try_ticks: 0,
        }
    }
}

impl Goal for TurtleGoHomeGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(turtle) = turtle(mob) else {
            return false;
        };
        if AgeableMob::is_baby(turtle) {
            return false;
        }
        if turtle.has_egg() {
            return true;
        }
        rand::random_range(0..reduced_tick_delay(GO_HOME_CHANCE)) == 0
            && !turtle
                .home_pos()
                .closer_to_center_than(turtle.position(), GO_HOME_DISTANCE)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(turtle) = turtle(mob) {
            turtle.set_going_home(true);
        }
        self.stuck = false;
        self.close_to_home_try_ticks = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(turtle) = turtle(mob) {
            turtle.set_going_home(false);
        }
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        turtle(mob).is_some_and(|turtle| {
            !turtle
                .home_pos()
                .closer_to_center_than(turtle.position(), HOME_REACHED_DISTANCE)
        }) && !self.stuck
            && self.close_to_home_try_ticks <= reduced_tick_delay(GO_HOME_GIVE_UP_TICKS)
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(turtle) = turtle(mob) else {
            return;
        };
        let home_pos = turtle.home_pos();
        let close_to_home =
            home_pos.closer_to_center_than(turtle.position(), CLOSE_TO_HOME_DISTANCE);
        if close_to_home {
            self.close_to_home_try_ticks += 1;
        }
        if !turtle.mob_base().navigation().lock().is_done() {
            return;
        }

        let home = bottom_center(home_pos);
        let mut next = step_towards(turtle, home);
        if let Some(step) = next
            && !close_to_home
            && let Some(world) = turtle.level()
            && world
                .get_block_state(BlockPos::containing(step.x, step.y, step.z))
                .get_block()
                != &vanilla_blocks::WATER
        {
            next = default_random_pos_towards(
                turtle,
                STEP_HORIZONTAL,
                WATER_STEP_VERTICAL,
                home,
                WIDE_STEP_SPREAD,
            );
        }
        let Some(next) = next else {
            self.stuck = true;
            return;
        };
        turtle.move_to_pos(next, self.speed_modifier);
    }
}

/// Vanilla `Turtle.TurtleGoToWaterGoal`: a turtle on land heads for nearby water.
pub(super) struct TurtleGoToWaterGoal {
    inner: MoveToBlockGoal,
}

impl TurtleGoToWaterGoal {
    /// Vanilla passes 2.0 for babies, but asks while the goals register in the
    /// constructor, before any turtle is a baby, so every turtle uses `speed_modifier`.
    pub(super) fn new(speed_modifier: f64) -> Self {
        Self {
            inner: MoveToBlockGoal::new(speed_modifier, GO_TO_WATER_SEARCH_RANGE, Self::is_water)
                .with_vertical_search_start(GO_TO_WATER_VERTICAL_SEARCH_START)
                .with_recalculate_path_interval(GO_TO_WATER_RECALCULATE_PATH_INTERVAL),
        }
    }

    fn is_water(level: &World, pos: BlockPos) -> bool {
        level.get_block_state(pos).get_block() == &vanilla_blocks::WATER
    }
}

impl Goal for TurtleGoToWaterGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(turtle) = turtle(mob) else {
            return false;
        };
        let wants_water = if AgeableMob::is_baby(turtle) && !turtle.is_in_water() {
            true
        } else {
            !turtle.is_going_home() && !turtle.is_in_water() && !turtle.has_egg()
        };
        wants_water && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        !mob.is_in_water()
            && self.inner.try_ticks() <= GO_TO_WATER_GIVE_UP_TICKS
            && Self::is_water(&world, self.inner.block_pos())
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Turtle.TurtleLayEggGoal`: a turtle carrying an egg digs a nest in the sand
/// near home and lays it there.
pub(super) struct TurtleLayEggGoal {
    inner: MoveToBlockGoal,
}

impl TurtleLayEggGoal {
    pub(super) fn new(speed_modifier: f64) -> Self {
        Self {
            inner: MoveToBlockGoal::new(speed_modifier, LAY_EGG_SEARCH_RANGE, Self::is_nest_site),
        }
    }

    /// Sand with room above it for the eggs.
    fn is_nest_site(level: &World, pos: BlockPos) -> bool {
        level.get_block_state(pos.above()).is_air() && TurtleEggBlock::is_sand(level, pos)
    }

    fn wants_to_lay(turtle: &TurtleEntity) -> bool {
        turtle.has_egg()
            && turtle
                .home_pos()
                .closer_to_center_than(turtle.position(), LAY_EGG_HOME_DISTANCE)
    }

    /// Vanilla `TurtleLayEggGoal.tick`'s laying: eggs above the nest, and the turtle
    /// stays in love a while.
    fn lay_egg(&self, turtle: &TurtleEntity, world: &Arc<World>) {
        let pitch = LAY_EGG_SOUND_PITCH_MIN + rand::random::<f32>() * LAY_EGG_SOUND_PITCH_SPREAD;
        world.play_sound(
            &sound_events::ENTITY_TURTLE_LAY_EGG,
            SoundSource::Blocks,
            turtle.block_position(),
            LAY_EGG_SOUND_VOLUME,
            pitch,
            None,
        );
        let egg_pos = self.inner.block_pos().above();
        let eggs = rand::random_range(1..=MAX_CLUTCH) as u8;
        let egg_state = vanilla_blocks::TURTLE_EGG
            .default_state()
            .set_value(&BlockStateProperties::EGGS, eggs);
        world.set_block(egg_pos, egg_state, UpdateFlags::UPDATE_ALL);
        world.game_event(
            &vanilla_game_events::BLOCK_PLACE,
            egg_pos,
            &GameEventContext::new(Some(turtle), Some(egg_state)),
        );
        turtle.set_has_egg(false);
        turtle.set_laying_egg(false);
        turtle.set_in_love_time(IN_LOVE_TIME);
    }
}

impl Goal for TurtleLayEggGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        turtle(mob).is_some_and(Self::wants_to_lay) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob) && turtle(mob).is_some_and(Self::wants_to_lay)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        let Some(turtle) = turtle(mob) else {
            return;
        };
        if turtle.is_in_water() || !self.inner.is_reached_target() {
            return;
        }
        if turtle.lay_egg_counter() < 1 {
            turtle.set_laying_egg(true);
        } else if turtle.lay_egg_counter() > LAY_EGG_DIG_TICKS
            && let Some(world) = turtle.level()
        {
            self.lay_egg(turtle, &world);
        }
        if turtle.is_laying_egg() {
            turtle.increment_lay_egg_counter();
        }
    }
}

/// Vanilla `Turtle.TurtleRandomStrollGoal`: strolls only on land, and not while heading
/// home or carrying an egg.
pub(super) struct TurtleRandomStrollGoal {
    inner: RandomStrollGoal,
}

impl TurtleRandomStrollGoal {
    pub(super) const fn new(speed_modifier: f64, interval: i32) -> Self {
        Self {
            inner: RandomStrollGoal::with_interval(speed_modifier, interval),
        }
    }
}

impl Goal for TurtleRandomStrollGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        turtle(mob).is_some_and(|turtle| {
            !turtle.is_in_water() && !turtle.is_going_home() && !turtle.has_egg()
        }) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}

/// Vanilla `Turtle.TurtleTravelGoal`: a swimming turtle sets out for a far-away spot.
pub(super) struct TurtleTravelGoal {
    speed_modifier: f64,
    stuck: bool,
}

impl TurtleTravelGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            stuck: false,
        }
    }
}

impl Goal for TurtleTravelGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        turtle(mob).is_some_and(|turtle| {
            !turtle.is_going_home() && !turtle.has_egg() && turtle.is_in_water()
        })
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(turtle) = turtle(mob) else {
            return;
        };
        let x_offset = rand::random_range(-TRAVEL_HORIZONTAL_REACH..=TRAVEL_HORIZONTAL_REACH);
        let mut y_offset = rand::random_range(-TRAVEL_VERTICAL_REACH..=TRAVEL_VERTICAL_REACH);
        let z_offset = rand::random_range(-TRAVEL_HORIZONTAL_REACH..=TRAVEL_HORIZONTAL_REACH);
        let position = turtle.position();
        let sea_level = turtle.level().map_or(0, |world| world.sea_level());
        if f64::from(y_offset) + position.y > f64::from(sea_level - 1) {
            y_offset = 0;
        }
        turtle.set_travel_pos(Some(BlockPos::containing(
            f64::from(x_offset) + position.x,
            f64::from(y_offset) + position.y,
            f64::from(z_offset) + position.z,
        )));
        self.stuck = false;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(turtle) = turtle(mob) else {
            return;
        };
        let Some(travel_pos) = turtle.travel_pos() else {
            self.stuck = true;
            return;
        };
        if !turtle.mob_base().navigation().lock().is_done() {
            return;
        }

        let next = step_towards(turtle, bottom_center(travel_pos)).filter(|next| {
            let x = fast_floor(next.x);
            let z = fast_floor(next.z);
            turtle.level().is_some_and(|world| {
                world.has_chunks_at(
                    x - TRAVEL_LOADED_RADIUS,
                    z - TRAVEL_LOADED_RADIUS,
                    x + TRAVEL_LOADED_RADIUS,
                    z + TRAVEL_LOADED_RADIUS,
                )
            })
        });
        let Some(next) = next else {
            self.stuck = true;
            return;
        };
        turtle.move_to_pos(next, self.speed_modifier);
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.mob_base().navigation().lock().is_done()
            && !self.stuck
            && turtle(mob).is_some_and(|turtle| {
                !turtle.is_going_home() && !turtle.is_in_love() && !turtle.has_egg()
            })
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(turtle) = turtle(mob) {
            turtle.set_travel_pos(None);
        }
    }
}
