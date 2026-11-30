use std::sync::Arc;

use glam::DVec3;
use steel_protocol::packets::game::SoundSource;
use steel_registry::sound_event::SoundEventRef;
use steel_utils::entity_events::EntityStatus;
use steel_utils::{BlockPos, Direction};

use super::{Behavior, BehaviorContext, BehaviorHooks, EntityTracker};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus, WalkTarget};
use crate::entity::ai::path::{Path, PathfindingContext};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::ai::walk::WalkPathEvaluator;
use crate::entity::mob::block_pos_distance_sqr;
use crate::entity::{Entity, PathfinderMob};

/// Vanilla `PrepareRamNearestTarget.TIME_OUT_DURATION`, in ticks.
pub const TIME_OUT_DURATION: i32 = 160;
/// Vanilla `getEdgeOfBlock`: the ram aims this far past the target block's center, in
/// blocks.
const EDGE_OFFSET: f64 = 0.5;
const PREPARE_RAM_VOLUME: f32 = 1.0;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// A target and the spot a ram at it starts from (vanilla `PrepareRamNearestTarget.RamCandidate`).
struct RamCandidate {
    start_position: BlockPos,
    target_position: BlockPos,
    target: LivingEntityHandle,
}

/// Walks to a spot in line with the nearest rammable target, lowers its head and then
/// sets the ram's target (vanilla `PrepareRamNearestTarget`).
pub struct PrepareRamNearestTarget<E: ?Sized> {
    get_cooldown_on_fail: fn(&E) -> i32,
    min_ram_distance: i32,
    max_ram_distance: i32,
    walk_speed: f32,
    ram_targeting: TargetingConditions,
    ram_prepare_time: i32,
    get_prepare_ram_sound: fn(&E) -> SoundEventRef,
    reached_ram_position_timestamp: Option<i64>,
    ram_candidate: Option<RamCandidate>,
}

impl<E: PathfinderMob> PrepareRamNearestTarget<E> {
    /// Rams targets passing `ram_targeting` from `min_ram_distance` to `max_ram_distance`
    /// blocks away, walking at `walk_speed` and preparing for `ram_prepare_time` ticks.
    /// Without a target the ram cools down for `get_cooldown_on_fail` ticks.
    #[must_use]
    pub(crate) fn new(
        get_cooldown_on_fail: fn(&E) -> i32,
        min_ram_distance: i32,
        max_ram_distance: i32,
        walk_speed: f32,
        ram_targeting: TargetingConditions,
        ram_prepare_time: i32,
        get_prepare_ram_sound: fn(&E) -> SoundEventRef,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::RAM_COOLDOWN_TICKS.key(), MemoryStatus::ValueAbsent),
                (
                    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
                    MemoryStatus::ValuePresent,
                ),
                (memory::RAM_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            TIME_OUT_DURATION,
            Self {
                get_cooldown_on_fail,
                min_ram_distance,
                max_ram_distance,
                walk_speed,
                ram_targeting,
                ram_prepare_time,
                get_prepare_ram_sound,
                reached_ram_position_timestamp: None,
                ram_candidate: None,
            },
        )
    }

    /// Vanilla `getEdgeOfBlock`: the near edge of `target_pos` as seen from `start_ram_pos`.
    fn get_edge_of_block(start_ram_pos: BlockPos, target_pos: BlockPos) -> DVec3 {
        let x_offset = EDGE_OFFSET * f64::from((target_pos.x() - start_ram_pos.x()).signum());
        let z_offset = EDGE_OFFSET * f64::from((target_pos.z() - start_ram_pos.z()).signum());
        target_pos.get_bottom_center() + DVec3::new(x_offset, 0.0, z_offset)
    }

    /// The reachable spot closest to the body that lies in line with the target, at
    /// least `min_ram_distance` blocks from it along walkable ground.
    fn calculate_ramming_start_position(
        &self,
        body: &E,
        ramable_target: &LivingEntityHandle,
    ) -> Option<BlockPos> {
        let target_pos = ramable_target.block_position();
        if !Self::is_walkable_block(body, target_pos) {
            return None;
        }

        let mut possible_ram_positions = Vec::new();
        for direction in Direction::HORIZONTAL {
            let mut walkable_pos_furthest_away_from_target = target_pos;
            for _ in 0..self.max_ram_distance {
                let next = walkable_pos_furthest_away_from_target.relative(direction);
                if !Self::is_walkable_block(body, next) {
                    break;
                }
                walkable_pos_furthest_away_from_target = next;
            }

            let manhattan = (walkable_pos_furthest_away_from_target.x() - target_pos.x()).abs()
                + (walkable_pos_furthest_away_from_target.y() - target_pos.y()).abs()
                + (walkable_pos_furthest_away_from_target.z() - target_pos.z()).abs();
            if manhattan >= self.min_ram_distance {
                possible_ram_positions.push(walkable_pos_furthest_away_from_target);
            }
        }

        let body_pos = body.block_position();
        possible_ram_positions.sort_by(|left, right| {
            block_pos_distance_sqr(body_pos, *left)
                .total_cmp(&block_pos_distance_sqr(body_pos, *right))
        });
        possible_ram_positions.into_iter().find(|pos| {
            body.create_path_to(*pos, 0)
                .as_ref()
                .is_some_and(Path::can_reach)
        })
    }

    fn is_walkable_block(body: &E, target_pos: BlockPos) -> bool {
        let Some(world) = body.level() else {
            return false;
        };
        let mut context = PathfindingContext::new(world.as_ref(), body.block_position());
        body.is_stable_destination(target_pos)
            && body.get_pathfinding_malus(WalkPathEvaluator::path_type_static(
                &mut context,
                target_pos,
            )) == 0.0
    }

    fn choose_ram_position(&mut self, body: &E, ramable_target: LivingEntityHandle) {
        self.reached_ram_position_timestamp = None;
        self.ram_candidate = self
            .calculate_ramming_start_position(body, &ramable_target)
            .map(|start_position| RamCandidate {
                start_position,
                target_position: ramable_target.block_position(),
                target: ramable_target,
            });
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for PrepareRamNearestTarget<E> {
    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let target = ctx
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .and_then(|living_entities| {
                living_entities.find_closest(body, |entity| {
                    entity.living().is_some_and(|living| {
                        self.ram_targeting.test(ctx.world, Some(body), living)
                    })
                })
            });
        if let Some(target) = target {
            self.choose_ram_position(body, target);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        if !brain.has_memory_value(&memory::RAM_TARGET) {
            ctx.body.broadcast_entity_event(EntityStatus::EndRam);
            brain.set_memory(
                &memory::RAM_COOLDOWN_TICKS,
                (self.get_cooldown_on_fail)(ctx.body),
            );
        }
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, E>) -> bool {
        self.ram_candidate
            .as_ref()
            .is_some_and(|candidate| Entity::is_alive(candidate.target.entity().as_ref()))
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let brain = ctx.brain();
        let Some(candidate) = self.ram_candidate.as_ref() else {
            return;
        };
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_block(
                candidate.start_position,
                self.walk_speed,
                WALK_TARGET_CLOSE_ENOUGH_DIST,
            ),
        );
        brain.set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(Arc::clone(candidate.target.entity()), true).into(),
        );

        let did_target_move = candidate.target.block_position() != candidate.target_position;
        if did_target_move {
            body.broadcast_entity_event(EntityStatus::EndRam);
            body.mob_base().navigation().lock().stop();
            let target = candidate.target.clone();
            self.choose_ram_position(body, target);
            return;
        }

        let start_ram_pos = body.block_position();
        if start_ram_pos != candidate.start_position {
            return;
        }
        body.broadcast_entity_event(EntityStatus::StartRam);
        let reached = *self
            .reached_ram_position_timestamp
            .get_or_insert(ctx.game_time);
        if ctx.game_time - reached >= i64::from(self.ram_prepare_time) {
            brain.set_memory(
                &memory::RAM_TARGET,
                Self::get_edge_of_block(start_ram_pos, candidate.target_position),
            );
            ctx.world.play_sound_at(
                (self.get_prepare_ram_sound)(body),
                SoundSource::Neutral,
                body.position(),
                PREPARE_RAM_VOLUME,
                body.voice_pitch(),
                None,
            );
            self.ram_candidate = None;
        }
    }
}
