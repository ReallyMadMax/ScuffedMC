use std::sync::Arc;

use glam::DVec3;
use steel_math::fast_floor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::is_face_full;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{vanilla_attributes, vanilla_entities};
use steel_utils::{BlockPos, ChunkPos, Direction};

use super::{Mob, TARGET_REACH_DISTANCE_SQR};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::ai::brain::memory;
use crate::entity::ai::fly::FlyNodeEvaluator;
use crate::entity::ai::goal::{Goal, GoalControl};
use crate::entity::ai::navigation::{
    NavigationPathRequest, NavigationRecomputeRequest, NavigationTickContext, NavigationType,
    path_move_target,
};
use crate::entity::ai::node_evaluator::NodeEvaluator;
use crate::entity::ai::path::{Path, PathType};
use crate::entity::ai::swim::SwimNodeEvaluator;
use crate::entity::ai::walk::{MobPathSettings, WalkNodeEvaluator};
use crate::entity::{Entity, LivingEntity, SharedEntity};
use crate::physics::WorldCollisionProvider;
use crate::world::{ClipBlockShape, ClipFluid, LevelReader, World};

pub(super) const LEASH_CLOSE_RANGE_WANTED_DISTANCE: f64 = 2.0;
const MAX_FLOATABLE_SURFACE_SCAN_BLOCKS: usize = 16;
/// Fraction of the mob's height its navigation position sits above its feet when
/// swimming (vanilla `getY(0.5)`).
const SWIMMING_NAVIGATION_HEIGHT_SCALE: f64 = 0.5;
/// How often a flying search notifies the mob that pathfinding starts and ends.
const FLY_PATHFINDING_NOTIFICATIONS: usize = 2;

pub(super) fn tick_path_navigation_target<M: Mob + ?Sized>(
    mob: &M,
    world: &Arc<World>,
    game_time: i64,
    can_update_path: bool,
) {
    let navigation_type = mob.mob_base().navigation().lock().navigation_type();
    let can_move_directly_to_next_node =
        can_move_directly_to_next_node(mob, world, navigation_type);
    let (target, speed_modifier) = {
        let mut navigation = mob.mob_base().navigation().lock();
        let ground_mob_position = match navigation_type {
            NavigationType::Ground => {
                ground_navigation_temp_mob_pos(mob, world.as_ref(), navigation.can_float())
            }
            NavigationType::Amphibious | NavigationType::Frog | NavigationType::WaterBound => {
                swimming_navigation_temp_mob_pos(mob)
            }
            NavigationType::Flying | NavigationType::BabyFlying => mob.position(),
        };
        let context = NavigationTickContext {
            ground_mob_position,
            mob_position: mob.position(),
            mob_bounding_box_width: mob.base().dimensions().width,
            mob_speed: mob.get_speed(),
            game_time,
            can_move_directly_to_next_node,
        };
        let next_target = if can_update_path {
            navigation.next_move_target(context)
        } else {
            navigation.next_move_target_without_path_update(context, mob.on_ground())
        };
        let Some(target) = next_target else {
            return;
        };
        target
    };

    let target_pos = BlockPos::containing(target.x, target.y, target.z);
    let ground_y = if navigation_type != NavigationType::Ground
        || world.get_block_state(target_pos.below()).is_air()
    {
        target.y
    } else {
        WalkNodeEvaluator::floor_level(world.as_ref(), target_pos)
    };
    mob.set_wanted_position(DVec3::new(target.x, ground_y, target.z), speed_modifier);
}

/// Vanilla `WallClimberNavigation.tick` once the path is done: head straight for the kept
/// target until within the mob's width of it (or of its column, when above it).
fn tick_wall_climber_target<M: Mob + ?Sized>(mob: &M, target: BlockPos) {
    let position = mob.position();
    let width = f64::from(mob.base().dimensions().width);
    let closer_to_center = |pos: BlockPos| {
        let center = DVec3::new(
            f64::from(pos.x()) + 0.5,
            f64::from(pos.y()) + 0.5,
            f64::from(pos.z()) + 0.5,
        );
        center.distance_squared(position) < width * width
    };
    let column = BlockPos::containing(f64::from(target.x()), position.y, f64::from(target.z()));
    let reached =
        closer_to_center(target) || position.y > f64::from(target.y()) && closer_to_center(column);
    if reached {
        mob.mob_base().navigation().lock().clear_path_to_position();
        return;
    }
    let speed_modifier = mob.mob_base().navigation().lock().speed_modifier();
    mob.set_wanted_position(
        DVec3::new(
            f64::from(target.x()),
            f64::from(target.y()),
            f64::from(target.z()),
        ),
        speed_modifier,
    );
}

/// Vanilla `getTempMobPos` of amphibious and water-bound navigation.
fn swimming_navigation_temp_mob_pos<M: Mob + ?Sized>(mob: &M) -> DVec3 {
    let position = mob.position();
    DVec3::new(
        position.x,
        position.y + f64::from(mob.base().dimensions().height) * SWIMMING_NAVIGATION_HEIGHT_SCALE,
        position.z,
    )
}

/// Vanilla `canMoveDirectly` towards the next path node's entity position: never on
/// ground navigation, in liquid for amphibious navigation, always for water-bound and
/// flying navigation, and only through a clear collider line (vanilla
/// `isClearForMovementBetween`, which fluids block only for `FlyingPathNavigation`).
fn can_move_directly_to_next_node<M: Mob + ?Sized>(
    mob: &M,
    world: &Arc<World>,
    navigation_type: NavigationType,
) -> bool {
    let may_move_directly = match navigation_type {
        NavigationType::Ground => false,
        NavigationType::Amphibious | NavigationType::Frog => mob.is_in_liquid(),
        NavigationType::WaterBound | NavigationType::Flying | NavigationType::BabyFlying => true,
    };
    if !may_move_directly {
        return false;
    }

    let Some(stop) = mob
        .mob_base()
        .navigation()
        .lock()
        .path()
        .and_then(|path| path_move_target(path, mob.base().dimensions().width))
    else {
        return false;
    };
    let start = if navigation_type.is_flying() {
        mob.position()
    } else {
        swimming_navigation_temp_mob_pos(mob)
    };
    let to = DVec3::new(
        stop.x,
        stop.y + f64::from(mob.base().dimensions().height) * SWIMMING_NAVIGATION_HEIGHT_SCALE,
        stop.z,
    );
    if navigation_type == NavigationType::Flying {
        return world
            .clip(start, to, ClipBlockShape::Collider, ClipFluid::Any)
            .miss;
    }
    world.is_block_collision_path_clear(
        start,
        to,
        BlockCollisionContext::entity(mob.position().y, mob.is_descending()),
    )
}

fn ground_navigation_temp_mob_pos<M: Mob + ?Sized>(
    mob: &M,
    world: &World,
    can_float: bool,
) -> DVec3 {
    let position = mob.position();
    DVec3::new(
        position.x,
        f64::from(ground_navigation_surface_y(mob, world, can_float)),
        position.z,
    )
}

fn ground_navigation_surface_y<M: Mob + ?Sized>(mob: &M, world: &World, can_float: bool) -> i32 {
    if !mob.is_in_water() || !can_float {
        return fast_floor(mob.position().y + 0.5);
    }

    let block_pos = mob.block_position();
    let mut surface = block_pos;

    for _ in 0..=MAX_FLOATABLE_SURFACE_SCAN_BLOCKS {
        let fluid = world.get_block_state(surface).get_fluid_state();
        if !fluid.fluid_id.has_tag(&FluidTag::ENTITY_FLOATABLE) {
            return surface.y();
        }

        surface = surface.above();
    }

    block_pos.y()
}

pub trait PathfinderMob: Mob {
    fn controlled_pathfinder_vehicle(&self) -> Option<SharedEntity> {
        let vehicle = self.controlled_mob_vehicle()?;
        vehicle.as_pathfinder_mob()?;
        Some(vehicle)
    }

    /// Scores a pathfinding position in the mob's own level.
    fn get_walk_target_value(&self, pos: BlockPos) -> f32 {
        self.level()
            .map_or(0.0, |world| self.get_walk_target_value_in(pos, &world))
    }

    /// Scores a pathfinding position in `level`: animals favor light, monsters darkness.
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if let Some(monster) = self.as_monster() {
            monster.get_walk_target_value_monster(pos, level)
        } else if let Some(animal) = self.as_animal() {
            animal.animal_walk_target_value(pos, level)
        } else {
            0.0
        }
    }

    fn can_update_path(&self) -> bool {
        let (navigation_type, can_float) = {
            let navigation = self.mob_base().navigation().lock();
            (navigation.navigation_type(), navigation.can_float())
        };
        match navigation_type {
            NavigationType::Ground => {
                self.on_ground() || self.is_in_liquid() || self.is_passenger()
            }
            NavigationType::Amphibious | NavigationType::Frog => true,
            NavigationType::WaterBound => {
                self.entity_type() == &vanilla_entities::DOLPHIN || self.is_in_liquid()
            }
            NavigationType::Flying | NavigationType::BabyFlying => {
                can_float && self.is_in_liquid() || !self.is_passenger()
            }
        }
    }

    fn can_path_to_targets_below_surface(&self) -> bool {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.can_path_to_targets_below_surface();
        }

        self.mob_base()
            .navigation()
            .lock()
            .can_path_to_targets_below_surface()
    }

    fn can_reach_living_target(&self, target: &dyn LivingEntity) -> bool {
        let target_pos = target.block_position();
        self.create_path_to(target_pos, 0)
            .is_some_and(|path| path_end_node_can_reach_target(&path, target_pos))
    }

    fn tick_pathfinder_path_navigation(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let climber_done = {
            let navigation = self.mob_base().navigation().lock();
            (navigation.is_wall_climber() && navigation.is_done())
                .then(|| navigation.path_to_position())
        };
        if let Some(target) = climber_done {
            if let Some(target) = target {
                tick_wall_climber_target(self, target);
            }
            return;
        }
        let game_time = world.game_time();
        let can_update_path = self.can_update_path();
        let recompute_request = {
            let mut navigation = self.mob_base().navigation().lock();
            navigation.tick();
            navigation.take_delayed_recompute_request(game_time, can_update_path)
        };
        if let Some(request) = recompute_request {
            self.recompute_path(request);
        }

        tick_path_navigation_target(self, &world, game_time, self.can_update_path());
    }

    fn tick_pathfinder_goal_selectors(&self, entity: &SharedEntity)
    where
        Self: Sized,
    {
        let id_based_tick_count = self.tick_count().wrapping_add(self.id());
        let mut target_selector = self.mob_base().target_selector().lock();
        let mut goal_selector = self.mob_base().goal_selector().lock();
        if id_based_tick_count % 2 != 0 && self.tick_count() > 1 {
            target_selector.tick_running_goals(self, entity, false);
            goal_selector.tick_running_goals(self, entity, false);
        } else {
            target_selector.tick(self, entity);
            goal_selector.tick(self, entity);
        }
    }

    fn is_stable_destination(&self, pos: BlockPos) -> bool {
        let navigation_type = self.mob_base().navigation().lock().navigation_type();
        self.level().is_some_and(|world| match navigation_type {
            NavigationType::Ground => world.get_block_state(pos.below()).is_solid_render(),
            NavigationType::Amphibious | NavigationType::Frog => {
                !world.get_block_state(pos.below()).is_air()
            }
            NavigationType::WaterBound => !world.get_block_state(pos).is_solid_render(),
            NavigationType::Flying | NavigationType::BabyFlying => {
                let state = world.get_block_state(pos);
                let shape = BLOCK_BEHAVIORS
                    .get_behavior(state.get_block())
                    .get_collision_shape(
                        state,
                        world.as_ref(),
                        pos,
                        BlockCollisionContext::entity(self.position().y, self.is_descending()),
                    );
                is_face_full(shape, Direction::Up)
            }
        })
    }

    fn create_path_to(&self, target: BlockPos, reach_range: i32) -> Option<Path> {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.create_path_to(target, reach_range);
        }

        self.mob_base()
            .navigation()
            .lock()
            .remember_path_to_position(target);
        let world = self.level()?;
        if self.mob_base().navigation().lock().navigation_type() != NavigationType::Ground {
            return self.create_path_to_targets(&world, &[target], reach_range);
        }
        if !world.has_full_chunk(ChunkPos::from_block_pos(target)) {
            return None;
        }

        let target = path_target_for_mob(self, world.as_ref(), target);
        let targets = [target];
        self.create_path_to_targets(&world, &targets, reach_range)
    }

    /// Vanilla `PathNavigation.createPath(BlockPos, reachRange, maxPathLength)`: a path
    /// no longer than `max_path_length`, to `target` itself without ground adjustment.
    fn create_path_to_with_max_length(
        &self,
        target: BlockPos,
        reach_range: i32,
        max_path_length: f32,
    ) -> Option<Path> {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.create_path_to_with_max_length(target, reach_range, max_path_length);
        }

        let world = self.level()?;
        let targets = [target];
        self.create_path_to_targets_with_max_length(
            &world,
            &targets,
            reach_range,
            Some(max_path_length),
        )
    }

    fn recompute_path(&self, request: NavigationRecomputeRequest) {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            pathfinder.recompute_path(request);
            return;
        }

        let path = self.create_path_to(request.target_pos, request.reach_range);
        self.mob_base()
            .navigation()
            .lock()
            .complete_recompute_path(path, request.game_time);
    }

    fn move_to_pos(&self, target: DVec3, speed_modifier: f64) -> bool {
        self.move_to_pos_with_reach(target, 1, speed_modifier)
    }

    fn move_to_pos_with_reach(&self, target: DVec3, reach_range: i32, speed_modifier: f64) -> bool {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.move_to_pos_with_reach(target, reach_range, speed_modifier);
        }

        let target_pos = BlockPos::containing(target.x, target.y, target.z);
        self.mob_base()
            .navigation()
            .lock()
            .remember_path_to_position(target_pos);
        let Some(world) = self.level() else {
            self.mob_base().navigation().lock().stop();
            return false;
        };
        let ground =
            self.mob_base().navigation().lock().navigation_type() == NavigationType::Ground;
        if ground && !world.has_full_chunk(ChunkPos::from_block_pos(target_pos)) {
            self.mob_base().navigation().lock().stop();
            return false;
        }

        let target_pos = if ground {
            path_target_for_mob(self, world.as_ref(), target_pos)
        } else {
            target_pos
        };
        let targets = [target_pos];
        if self
            .mob_base()
            .navigation()
            .lock()
            .reuse_current_path_to_targets(
                world.as_ref(),
                &targets,
                speed_modifier,
                self.position(),
            )
        {
            return true;
        }

        let path = self.create_path_to_targets(&world, &targets, reach_range);
        if path.is_none() {
            // Vanilla `WallClimberNavigation.moveTo(Entity)`: without a path a climber
            // keeps its target and heads straight there. Steel has one move entry point,
            // so this also covers moves to a position.
            let mut navigation = self.mob_base().navigation().lock();
            if navigation.is_wall_climber() {
                navigation.set_speed_modifier(speed_modifier);
                return true;
            }
        }
        self.move_to_path(path, speed_modifier)
    }

    fn move_to_path(&self, path: Option<Path>, speed_modifier: f64) -> bool {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.move_to_path(path, speed_modifier);
        }

        let Some(world) = self.level() else {
            self.mob_base().navigation().lock().stop();
            return false;
        };
        let mut navigation = self.mob_base().navigation().lock();
        let Some(path) = path else {
            navigation.stop();
            return false;
        };

        navigation.move_to(world.as_ref(), path, speed_modifier, self.position())
    }

    fn is_path_finding(&self) -> bool {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.is_path_finding();
        }

        !self.mob_base().navigation().lock().is_done()
    }

    /// Whether the brain remembers panicking or, for goal-driven mobs, a panic goal runs.
    fn is_panicking(&self) -> bool {
        let brain = self.living_base().brain();
        if !brain.is_brain_dead() && brain.has_memory_value(&memory::IS_PANICKING) {
            return true;
        }

        self.mob_base()
            .goal_selector()
            .lock()
            .has_running_panic_goal()
    }

    fn should_stay_close_to_leash_holder(&self) -> bool {
        true
    }

    fn follow_leash_speed(&self) -> f64 {
        1.0
    }

    fn when_leashed_to_pathfinder(&self, holder: &dyn Entity) {
        let radius = self.leash_elastic_distance() as i32 - 1;
        self.set_home_to(holder.block_position(), radius);
        holder.notify_leash_holder(self.as_entity_event_source());
    }

    /// Re-enables MOVE and follows a nearby holder unless panicking.
    fn close_range_leash_behaviour_pathfinder(&self, holder: &dyn Entity) {
        if !self.should_stay_close_to_leash_holder() || self.is_panicking() {
            return;
        }

        self.mob_base()
            .goal_selector()
            .lock()
            .enable_control(GoalControl::Move);
        let distance_to = (holder.position() - self.position()).length();
        let delta = (holder.position() - self.position()).normalize_or_zero()
            * (distance_to - LEASH_CLOSE_RANGE_WANTED_DISTANCE).max(0.0);
        self.move_to_pos(self.position() + delta, self.follow_leash_speed());
    }

    /// Stops and removes matching goals. Lives on `PathfinderMob` rather than
    /// vanilla's `Mob` because Steel's goal hooks require pathfinding mobs.
    fn remove_all_goals(&self, predicate: impl FnMut(&dyn Goal) -> bool)
    where
        Self: Sized,
    {
        self.mob_base()
            .goal_selector()
            .lock()
            .remove_all_goals(self, predicate);
    }

    fn remove_free_will(&self)
    where
        Self: Sized,
    {
        self.remove_all_goals(|_| true);
        self.living_base().brain().remove_all_behaviors();
    }

    fn create_path_to_targets(
        &self,
        world: &Arc<World>,
        targets: &[BlockPos],
        reach_range: i32,
    ) -> Option<Path> {
        self.create_path_to_targets_with_max_length(world, targets, reach_range, None)
    }

    /// Like [`Self::create_path_to_targets`], with `max_path_length` replacing the
    /// navigation's follow-range length when given.
    fn create_path_to_targets_with_max_length(
        &self,
        world: &Arc<World>,
        targets: &[BlockPos],
        reach_range: i32,
        max_path_length: Option<f32>,
    ) -> Option<Path> {
        if let Some(vehicle) = self.controlled_pathfinder_vehicle()
            && let Some(pathfinder) = vehicle.as_pathfinder_mob()
        {
            return pathfinder.create_path_to_targets_with_max_length(
                world,
                targets,
                reach_range,
                max_path_length,
            );
        }

        if targets.is_empty()
            || self.position().y < f64::from(world.min_y())
            || !self.can_update_path()
        {
            return None;
        }

        let follow_range = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::FOLLOW_RANGE);
        let max_path_length = {
            let mut navigation = self.mob_base().navigation().lock();
            navigation.update_pathfinder_max_visited_nodes(follow_range);
            max_path_length.unwrap_or_else(|| navigation.max_path_length(follow_range))
        };

        let request = NavigationPathRequest {
            mob_position: self.block_position(),
            targets,
            max_path_length,
            reach_range,
        };
        let (navigation_type, reuses_current_path) = {
            let navigation = self.mob_base().navigation().lock();
            (
                navigation.navigation_type(),
                navigation.reusable_current_path(targets).is_some(),
            )
        };
        // Vanilla `WalkNodeEvaluator.prepare` and `done` call these around a search,
        // which never runs while the current path is reused. `FlyNodeEvaluator`
        // overrides both and calls them again on top of its superclass.
        let notifies_pathfinding =
            !reuses_current_path && navigation_type != NavigationType::WaterBound;
        let notifications = if navigation_type.is_flying() {
            FLY_PATHFINDING_NOTIFICATIONS
        } else {
            1
        };
        if notifies_pathfinding {
            for _ in 0..notifications {
                self.on_pathfinding_start();
            }
        }
        if matches!(
            navigation_type,
            NavigationType::Amphibious | NavigationType::Frog
        ) {
            // Vanilla `AmphibiousNodeEvaluator.prepare` zeroes the mob's water malus for good.
            self.set_pathfinding_malus(PathType::Water, 0.0);
        }
        let settings = MobPathSettings::from_mob(self);
        let path = match navigation_type {
            NavigationType::Ground => {
                find_path_with(self, world, WalkNodeEvaluator::new(settings), request)
            }
            NavigationType::Amphibious => find_path_with(
                self,
                world,
                WalkNodeEvaluator::amphibious(settings, false),
                request,
            ),
            NavigationType::Frog => {
                find_path_with(self, world, WalkNodeEvaluator::frog(settings), request)
            }
            NavigationType::WaterBound => {
                let allow_breaching = self.entity_type() == &vanilla_entities::DOLPHIN;
                let settings = settings.with_can_pass_doors(false);
                find_path_with(
                    self,
                    world,
                    SwimNodeEvaluator::new(settings, allow_breaching),
                    request,
                )
            }
            NavigationType::Flying | NavigationType::BabyFlying => {
                find_path_with(self, world, FlyNodeEvaluator::new(settings), request)
            }
        };
        if notifies_pathfinding {
            for _ in 0..notifications {
                self.on_pathfinding_done();
            }
        }
        path
    }
}

/// Runs `mob`'s navigation path search with `evaluator`.
fn find_path_with<M: PathfinderMob + ?Sized>(
    mob: &M,
    world: &Arc<World>,
    mut evaluator: impl NodeEvaluator,
    request: NavigationPathRequest<'_>,
) -> Option<Path> {
    let collision_world =
        WorldCollisionProvider::for_path_navigation(world, mob.as_entity_event_source());
    let mut collision = |aabb| {
        collision_world.has_entity_context_collision(aabb, mob.position().y, mob.is_descending())
    };

    mob.mob_base().navigation().lock().create_path(
        &mut evaluator,
        world.as_ref(),
        &mut collision,
        request,
    )
}

pub(super) fn path_end_node_can_reach_target(path: &Path, target: BlockPos) -> bool {
    let Some(end_node) = path.end_node() else {
        return false;
    };
    let dx = end_node.x - target.x();
    let dz = end_node.z - target.z();
    f64::from(dx * dx + dz * dz) <= TARGET_REACH_DISTANCE_SQR
}

fn path_target_for_mob<M: PathfinderMob + ?Sized, L: LevelReader>(
    mob: &M,
    level: &L,
    target: BlockPos,
) -> BlockPos {
    if mob.can_path_to_targets_below_surface() {
        target
    } else {
        find_ground_path_target_surface(level, target)
    }
}

pub(super) fn find_ground_path_target_surface(
    level: &impl LevelReader,
    mut pos: BlockPos,
) -> BlockPos {
    if level.get_block_state(pos).is_air() {
        let mut column_pos = pos.below();
        while column_pos.y() >= level.min_y() && level.get_block_state(column_pos).is_air() {
            column_pos = column_pos.below();
        }
        if column_pos.y() >= level.min_y() {
            return column_pos.above();
        }

        column_pos = pos.at_y(pos.y() + 1);
        while column_pos.y() < level.max_y_exclusive() && level.get_block_state(column_pos).is_air()
        {
            column_pos = column_pos.above();
        }
        pos = column_pos;
    }

    if !level.get_block_state(pos).is_solid() {
        return pos;
    }

    let mut column_pos = pos.above();
    while column_pos.y() < level.max_y_exclusive() && level.get_block_state(column_pos).is_solid() {
        column_pos = column_pos.above();
    }
    column_pos
}
