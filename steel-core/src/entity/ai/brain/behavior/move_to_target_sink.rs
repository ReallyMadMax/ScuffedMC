use std::f32::consts::FRAC_PI_2;

use steel_utils::BlockPos;

use super::{Behavior, BehaviorContext, BehaviorHooks, PositionTracker};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::ai::goal::random_pos::default_random_pos_towards;
use crate::entity::ai::path::Path;
use crate::entity::mob::block_pos_distance_sqr;
use crate::entity::{Entity, PathfinderMob};

const DEFAULT_MIN_TIMEOUT: i32 = 150;
const DEFAULT_MAX_TIMEOUT: i32 = 250;
const MAX_COOLDOWN_BEFORE_RETRYING: i32 = 40;
/// Squared block distance the walk target may move before the path is recomputed.
const TARGET_MOVED_RECOMPUTE_DISTANCE_SQR: f64 = 4.0;
const PARTIAL_STEP_HORIZONTAL_DISTANCE: i32 = 10;
const PARTIAL_STEP_VERTICAL_DISTANCE: i32 = 7;

/// Which navigation path [`MoveToTargetSink::path`] is.
///
/// Vanilla compares `Path` object identity against the navigation's current path;
/// Steel navigation owns its path, so it stands in its path generation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PathIdentity {
    /// The navigation path with this generation.
    Navigation(u64),
    /// A path this behavior computed that navigation has not adopted.
    Unadopted,
}

/// Paths to `WALK_TARGET` and follows it (vanilla `MoveToTargetSink`).
pub struct MoveToTargetSink {
    remaining_cooldown: i32,
    path: Option<Path>,
    path_identity: PathIdentity,
    last_target_pos: Option<BlockPos>,
    speed_modifier: f32,
}

impl MoveToTargetSink {
    /// Gives up after 150 to 250 ticks.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Self::with_timeout(DEFAULT_MIN_TIMEOUT, DEFAULT_MAX_TIMEOUT)
    }

    /// Gives up after a uniformly chosen `min_timeout..=max_timeout` ticks.
    #[must_use]
    pub fn with_timeout(min_timeout: i32, max_timeout: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![
                (
                    memory::CANT_REACH_WALK_TARGET_SINCE.key(),
                    MemoryStatus::Registered,
                ),
                (memory::PATH.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValuePresent),
            ],
            min_timeout,
            max_timeout,
            Self {
                remaining_cooldown: 0,
                path: None,
                path_identity: PathIdentity::Unadopted,
                last_target_pos: None,
                speed_modifier: 0.0,
            },
        )
    }

    fn try_compute_path<E: PathfinderMob>(
        &mut self,
        ctx: &BehaviorContext<'_, E>,
        walk_target: &WalkTarget,
    ) -> bool {
        let body = ctx.body;
        let brain = ctx.brain();
        let target_pos = walk_target.target().current_block_position();
        self.set_path(body.create_path_to(target_pos, 0));
        self.speed_modifier = walk_target.speed_modifier();
        if Self::reached_target(body, walk_target) {
            brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
            return false;
        }

        if self.path.as_ref().is_some_and(Path::can_reach) {
            brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        } else if !brain.has_memory_value(&memory::CANT_REACH_WALK_TARGET_SINCE) {
            brain.set_memory(&memory::CANT_REACH_WALK_TARGET_SINCE, ctx.game_time);
        }

        if self.path.is_some() {
            return true;
        }

        let Some(partial_step) = default_random_pos_towards(
            body,
            PARTIAL_STEP_HORIZONTAL_DISTANCE,
            PARTIAL_STEP_VERTICAL_DISTANCE,
            target_pos.get_bottom_center(),
            f64::from(FRAC_PI_2),
        ) else {
            return false;
        };
        self.set_path(body.create_path_to(
            BlockPos::containing(partial_step.x, partial_step.y, partial_step.z),
            0,
        ));
        self.path.is_some()
    }

    fn set_path(&mut self, path: Option<Path>) {
        self.path = path;
        self.path_identity = PathIdentity::Unadopted;
    }

    fn reached_target(body: &impl Entity, walk_target: &WalkTarget) -> bool {
        let target = walk_target.target().current_block_position();
        let position = body.block_position();
        (target.x() - position.x()).abs()
            + (target.y() - position.y()).abs()
            + (target.z() - position.z()).abs()
            <= walk_target.close_enough_dist()
    }

    fn is_walk_target_spectator(walk_target: &WalkTarget) -> bool {
        match walk_target.target() {
            PositionTracker::Entity(tracker) => tracker.entity().is_spectator(),
            PositionTracker::Block(_) => false,
        }
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for MoveToTargetSink {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        if self.remaining_cooldown > 0 {
            self.remaining_cooldown -= 1;
            return false;
        }

        let brain = ctx.brain();
        let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET) else {
            return false;
        };
        let reached_target = Self::reached_target(ctx.body, &walk_target);
        if !reached_target && self.try_compute_path(ctx, &walk_target) {
            self.last_target_pos = Some(walk_target.target().current_block_position());
            return true;
        }

        brain.erase_memory(&memory::WALK_TARGET);
        if reached_target {
            brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
        }
        false
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        if self.path.is_none() || self.last_target_pos.is_none() {
            return false;
        }

        let Some(walk_target) = ctx.brain().get_memory(&memory::WALK_TARGET) else {
            return false;
        };
        !ctx.body.mob_base().navigation().lock().is_done()
            && !Self::reached_target(ctx.body, &walk_target)
            && !Self::is_walk_target_spectator(&walk_target)
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        if let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET)
            && !Self::reached_target(ctx.body, &walk_target)
            && ctx.body.mob_base().navigation().lock().is_stuck()
        {
            self.remaining_cooldown = rand::random_range(0..MAX_COOLDOWN_BEFORE_RETRYING);
        }

        ctx.body.mob_base().navigation().lock().stop();
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::PATH);
        self.path = None;
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.brain()
            .set_memory_or_erase(&memory::PATH, self.path.clone());
        let generation_before = ctx.body.mob_base().navigation().lock().path_generation();
        ctx.body
            .move_to_path(self.path.clone(), f64::from(self.speed_modifier));
        let generation = ctx.body.mob_base().navigation().lock().path_generation();
        self.path_identity = if generation == generation_before {
            PathIdentity::Unadopted
        } else {
            PathIdentity::Navigation(generation)
        };
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        let (navigation_path, navigation_generation) = {
            let navigation = ctx.body.mob_base().navigation().lock();
            (navigation.path().cloned(), navigation.path_generation())
        };
        let same_path = match (&self.path, &navigation_path) {
            (None, None) => true,
            (Some(_), Some(_)) => {
                self.path_identity == PathIdentity::Navigation(navigation_generation)
            }
            _ => false,
        };
        if !same_path {
            self.path_identity = PathIdentity::Navigation(navigation_generation);
            brain.set_memory_or_erase(&memory::PATH, navigation_path.clone());
            self.path = navigation_path;
        }

        let (Some(_), Some(last_target_pos)) = (&self.path, self.last_target_pos) else {
            return;
        };
        let Some(walk_target) = brain.get_memory(&memory::WALK_TARGET) else {
            return;
        };
        let target_pos = walk_target.target().current_block_position();
        if block_pos_distance_sqr(target_pos, last_target_pos) > TARGET_MOVED_RECOMPUTE_DISTANCE_SQR
            && self.try_compute_path(ctx, &walk_target)
        {
            self.last_target_pos = Some(walk_target.target().current_block_position());
            BehaviorHooks::<E>::start(self, ctx);
        }
    }
}
