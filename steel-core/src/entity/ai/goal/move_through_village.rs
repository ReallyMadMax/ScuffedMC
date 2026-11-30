//! Vanilla `MoveThroughVillageGoal`: near a village (at night, if so configured) the
//! mob walks to village POIs it has not visited yet.

use std::f64::consts::FRAC_PI_2;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::BlockPos;

use super::random_pos::{default_random_pos_towards, land_random_pos_weighted};
use super::selector::{Goal, GoalControls};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::ai::path::Path;
use crate::entity::{PathfinderMob, SharedEntity};
use crate::poi::{OccupationStatus, is_village_poi};
use crate::world::World;

/// Only starts within this many sections of a village.
const VILLAGE_SECTION_DISTANCE: i32 = 6;
const LAND_POS_HORIZONTAL_DIST: i32 = 15;
const LAND_POS_VERTICAL_DIST: i32 = 7;
/// POIs are searched this far around a candidate position.
const POI_SEARCH_RADIUS: i32 = 10;
const PARTIAL_STEP_HORIZONTAL_DIST: i32 = 10;
const PARTIAL_STEP_VERTICAL_DIST: i32 = 7;
/// Vanilla forgets the oldest visited POI past this many.
const MAX_VISITED: usize = 15;

pub(crate) struct MoveThroughVillageGoal {
    speed_modifier: f64,
    path: Option<Path>,
    poi_pos: BlockPos,
    only_at_night: bool,
    visited: Vec<BlockPos>,
    distance_to_poi: i32,
    can_deal_with_doors: fn(&dyn PathfinderMob) -> bool,
}

impl MoveThroughVillageGoal {
    #[must_use]
    pub(crate) const fn new(
        speed_modifier: f64,
        only_at_night: bool,
        distance_to_poi: i32,
        can_deal_with_doors: fn(&dyn PathfinderMob) -> bool,
    ) -> Self {
        Self {
            speed_modifier,
            path: None,
            poi_pos: BlockPos::ZERO,
            only_at_night,
            visited: Vec::new(),
            distance_to_poi,
            can_deal_with_doors,
        }
    }

    fn has_not_visited(&self, poi: BlockPos) -> bool {
        !self.visited.contains(&poi)
    }

    fn update_visited(&mut self) {
        if self.visited.len() > MAX_VISITED {
            self.visited.remove(0);
        }
    }

    /// Vanilla `PoiManager.find` for an occupied village POI not visited yet.
    fn find_unvisited_poi(&self, world: &World, center: BlockPos) -> Option<BlockPos> {
        world
            .poi_storage
            .lock()
            .get_in_range(
                &is_village_poi,
                center,
                POI_SEARCH_RADIUS,
                OccupationStatus::Occupied,
            )
            .into_iter()
            .map(|(pos, _)| pos)
            .find(|&pos| self.has_not_visited(pos))
    }

    /// Creates a path to `target`, with door handling as the mob allows.
    fn create_path(&self, mob: &dyn PathfinderMob, target: BlockPos) -> Option<Path> {
        let can_deal_with_doors = (self.can_deal_with_doors)(mob);
        mob.mob_base()
            .navigation()
            .lock()
            .set_can_open_doors(can_deal_with_doors);
        let path = mob.create_path_to(target, 0);
        mob.mob_base().navigation().lock().set_can_open_doors(true);
        path
    }
}

/// Vanilla `Vec3i.distSqr`.
fn dist_sqr(a: BlockPos, b: BlockPos) -> f64 {
    let dx = f64::from(a.x() - b.x());
    let dy = f64::from(a.y() - b.y());
    let dz = f64::from(a.z() - b.z());
    dx * dx + dy * dy + dz * dz
}

impl Goal for MoveThroughVillageGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let navigation_type = mob.mob_base().navigation().lock().navigation_type();
        if !navigation_type.can_navigate_ground() {
            return false;
        }
        self.update_visited();
        let Some(world) = mob.level() else {
            return false;
        };
        if self.only_at_night && world.is_bright_outside() {
            return false;
        }
        let pos = mob.block_position();
        if !world.is_close_to_village(pos, VILLAGE_SECTION_DISTANCE) {
            return false;
        }

        let land_pos = land_random_pos_weighted(
            mob,
            LAND_POS_HORIZONTAL_DIST,
            LAND_POS_VERTICAL_DIST,
            |candidate| {
                if !world.is_village(candidate) {
                    return f64::NEG_INFINITY;
                }
                self.find_unvisited_poi(&world, candidate)
                    .map_or(f64::NEG_INFINITY, |poi| -dist_sqr(poi, pos))
            },
        );
        let Some(land_pos) = land_pos else {
            return false;
        };
        let Some(poi_pos) = self.find_unvisited_poi(
            &world,
            BlockPos::containing(land_pos.x, land_pos.y, land_pos.z),
        ) else {
            return false;
        };
        self.poi_pos = poi_pos;

        let mut path = self.create_path(mob, poi_pos);
        if path.is_none() {
            let target = DVec3::new(
                f64::from(poi_pos.x()) + 0.5,
                f64::from(poi_pos.y()),
                f64::from(poi_pos.z()) + 0.5,
            );
            let Some(partial_step) = default_random_pos_towards(
                mob,
                PARTIAL_STEP_HORIZONTAL_DIST,
                PARTIAL_STEP_VERTICAL_DIST,
                target,
                FRAC_PI_2,
            ) else {
                return false;
            };
            path = self.create_path(
                mob,
                BlockPos::containing(partial_step.x, partial_step.y, partial_step.z),
            );
        }
        let Some(mut path) = path else {
            return false;
        };

        // Vanilla stops at the first wooden door on the path.
        let door_node = (0..path.node_count())
            .filter_map(|index| path.node(index))
            .map(|node| BlockPos::new(node.x, node.y, node.z))
            .find(|node| {
                let state = world.get_block_state(node.above());
                BLOCK_BEHAVIORS
                    .get_behavior(state.get_block())
                    .is_wooden_door(state)
            });
        if let Some(node) = door_node {
            match mob.create_path_to(node, 0) {
                Some(door_path) => path = door_path,
                None => return false,
            }
        }
        self.path = Some(path);
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if mob.mob_base().navigation().lock().is_done() {
            return false;
        }
        let reach = f64::from(mob.base().dimensions().width) + f64::from(self.distance_to_poi);
        !self.poi_pos.closer_to_center_than(mob.position(), reach)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.move_to_path(self.path.take(), self.speed_modifier);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if mob.mob_base().navigation().lock().is_done()
            || self
                .poi_pos
                .closer_to_center_than(mob.position(), f64::from(self.distance_to_poi))
        {
            self.visited.push(self.poi_pos);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        false
    }

    fn tick(&mut self, _mob: &dyn PathfinderMob, _entity: &SharedEntity) {}
}
