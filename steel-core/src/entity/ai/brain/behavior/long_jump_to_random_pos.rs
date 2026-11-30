//! Vanilla `LongJumpToRandomPos`, `LongJumpToPreferredBlock` and `LongJumpUtil`.

use std::f32::consts::PI;

use glam::DVec3;
use rand::seq::SliceRandom as _;
use steel_math::vector::normalize;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::EntityDimensions;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{vanilla_attributes, vanilla_blocks};
use steel_utils::value_providers::UniformIntProvider;
use steel_utils::{BlockPos, Identifier, WorldAabb};

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, BlockPosTracker};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::path::{Path, PathfindingContext};
use crate::entity::ai::walk::WalkPathEvaluator;
use crate::entity::mob::block_pos_distance_sqr;
use crate::entity::{Mob, PathfinderMob};
use crate::physics::WorldCollisionProvider;

/// Picks tried each start before giving up on finding a jump.
const FIND_JUMP_TRIES: i32 = 20;
/// Ticks between choosing a jump and leaping.
const PREPARE_JUMP_DURATION: i64 = 40;
/// Jumps are only taken where no path this long reaches the landing spot.
const MIN_PATHFIND_DISTANCE_TO_VALID_JUMP: f32 = 8.0;
const TIME_OUT_DURATION: i32 = 200;
/// Launch angles tried, in degrees.
const ALLOWED_ANGLES: [i32; 4] = [65, 70, 75, 80];
const JUMP_VOLUME: f32 = 1.0;
const JUMP_PITCH: f32 = 1.0;
/// Horizontal distance kept short of the landing spot's center.
const LANDING_INSET: f64 = 0.5;
/// Fraction of the computed launch velocity actually used.
const LAUNCH_VELOCITY_SCALE: f32 = 0.95;
/// Fraction of the smaller entity dimension between collision samples.
const COLLISION_SAMPLE_STEP_SCALE: f32 = 0.9;

/// Whether a long-jumping body may land at a position.
pub type AcceptableLandingSpot<E> = fn(&E, BlockPos) -> bool;

/// A landing spot and its pick weight, the rounded-up squared distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PossibleJump {
    target_pos: BlockPos,
    weight: i32,
}

/// Vanilla `LongJumpToPreferredBlock`'s extra state.
struct PreferredBlocks {
    tag: Identifier,
    chance: f32,
    not_preferred_jump_candidates: Vec<PossibleJump>,
    currently_wanting_preferred_ones: bool,
}

/// Prepares and leaps to a random reachable spot nearby (vanilla `LongJumpToRandomPos`),
/// optionally preferring spots above a block tag (vanilla `LongJumpToPreferredBlock`).
pub struct LongJumpToRandomPos<E: ?Sized> {
    time_between_long_jumps: UniformIntProvider,
    max_long_jump_height: i32,
    max_long_jump_width: i32,
    max_jump_velocity_multiplier: f32,
    jump_candidates: Vec<PossibleJump>,
    initial_position: Option<DVec3>,
    chosen_jump: Option<DVec3>,
    find_jump_tries: i32,
    prepare_jump_start: i64,
    get_jump_sound: fn(&E) -> SoundEventRef,
    acceptable_landing_spot: AcceptableLandingSpot<E>,
    preferred: Option<PreferredBlocks>,
}

impl<E: PathfinderMob> LongJumpToRandomPos<E> {
    /// Jumps up to `max_long_jump_width` blocks across and `max_long_jump_height` up or down.
    #[must_use]
    pub fn new(
        time_between_long_jumps: UniformIntProvider,
        max_long_jump_height: i32,
        max_long_jump_width: i32,
        max_jump_velocity_multiplier: f32,
        get_jump_sound: fn(&E) -> SoundEventRef,
        acceptable_landing_spot: AcceptableLandingSpot<E>,
    ) -> Behavior<Self> {
        Self::build(
            time_between_long_jumps,
            max_long_jump_height,
            max_long_jump_width,
            max_jump_velocity_multiplier,
            get_jump_sound,
            acceptable_landing_spot,
            None,
        )
    }

    fn build(
        time_between_long_jumps: UniformIntProvider,
        max_long_jump_height: i32,
        max_long_jump_width: i32,
        max_jump_velocity_multiplier: f32,
        get_jump_sound: fn(&E) -> SoundEventRef,
        acceptable_landing_spot: AcceptableLandingSpot<E>,
        preferred: Option<PreferredBlocks>,
    ) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (
                    memory::LONG_JUMP_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::LONG_JUMP_MID_JUMP.key(), MemoryStatus::ValueAbsent),
            ],
            TIME_OUT_DURATION,
            Self {
                time_between_long_jumps,
                max_long_jump_height,
                max_long_jump_width,
                max_jump_velocity_multiplier,
                jump_candidates: Vec::new(),
                initial_position: None,
                chosen_jump: None,
                find_jump_tries: 0,
                prepare_jump_start: 0,
                get_jump_sound,
                acceptable_landing_spot,
                preferred,
            },
        )
    }

    /// Vanilla `LongJumpToPreferredBlock`: with probability `preferred_blocks_chance` per
    /// jump, tries spots above `preferred_block_tag` first.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's LongJumpToPreferredBlock constructor"
    )]
    pub fn to_preferred_block(
        time_between_long_jumps: UniformIntProvider,
        max_long_jump_height: i32,
        max_long_jump_width: i32,
        max_jump_velocity_multiplier: f32,
        get_jump_sound: fn(&E) -> SoundEventRef,
        preferred_block_tag: Identifier,
        preferred_blocks_chance: f32,
        acceptable_landing_spot: AcceptableLandingSpot<E>,
    ) -> Behavior<Self> {
        Self::build(
            time_between_long_jumps,
            max_long_jump_height,
            max_long_jump_width,
            max_jump_velocity_multiplier,
            get_jump_sound,
            acceptable_landing_spot,
            Some(PreferredBlocks {
                tag: preferred_block_tag,
                chance: preferred_blocks_chance,
                not_preferred_jump_candidates: Vec::new(),
                currently_wanting_preferred_ones: false,
            }),
        )
    }

    /// Vanilla `LongJumpToRandomPos.defaultAcceptableLandingSpot`: solid ground below and
    /// no pathfinding malus at the spot.
    #[must_use]
    pub fn default_acceptable_landing_spot(body: &E, target_pos: BlockPos) -> bool {
        let Some(world) = body.level() else {
            return false;
        };
        let mut context = PathfindingContext::new(world.as_ref(), body.block_position());
        world.get_block_state(target_pos.below()).is_solid_render()
            && body.get_pathfinding_malus(WalkPathEvaluator::path_type_static(
                &mut context,
                target_pos,
            )) == 0.0
    }

    fn sample_cooldown(&self) -> i32 {
        BehaviorUtils::sample(self.time_between_long_jumps)
    }

    fn pick_candidate(&mut self, ctx: &BehaviorContext<'_, E>) {
        while !self.jump_candidates.is_empty() {
            let Some(candidate) = self.get_jump_candidate(ctx) else {
                continue;
            };
            let target_pos = candidate.target_pos;
            if !self.is_acceptable_landing_position(ctx.body, target_pos) {
                continue;
            }
            let Some(jump_vector) =
                self.calculate_optimal_jump_vector(ctx.body, target_pos.get_center())
            else {
                continue;
            };

            ctx.brain().set_memory(
                &memory::LOOK_TARGET,
                BlockPosTracker::new(target_pos).into(),
            );
            let path = ctx.body.create_path_to_with_max_length(
                target_pos,
                0,
                MIN_PATHFIND_DISTANCE_TO_VALID_JUMP,
            );
            if path.as_ref().is_none_or(|path| !Path::can_reach(path)) {
                self.chosen_jump = Some(jump_vector);
                self.prepare_jump_start = ctx.game_time;
                return;
            }
        }
    }

    fn get_jump_candidate(&mut self, ctx: &BehaviorContext<'_, E>) -> Option<PossibleJump> {
        let wants_preferred = self
            .preferred
            .as_ref()
            .is_some_and(|preferred| preferred.currently_wanting_preferred_ones);
        if !wants_preferred {
            return self.get_random_jump_candidate();
        }

        while !self.jump_candidates.is_empty() {
            let Some(candidate) = self.get_random_jump_candidate() else {
                continue;
            };
            let Some(preferred) = self.preferred.as_mut() else {
                return Some(candidate);
            };
            if ctx
                .world
                .get_block_state(candidate.target_pos.below())
                .get_block()
                .has_tag(&preferred.tag)
            {
                return Some(candidate);
            }
            preferred.not_preferred_jump_candidates.push(candidate);
        }

        let preferred = self.preferred.as_mut()?;
        (!preferred.not_preferred_jump_candidates.is_empty())
            .then(|| preferred.not_preferred_jump_candidates.remove(0))
    }

    /// Vanilla `WeightedRandom.getRandomItem`, removing the pick.
    fn get_random_jump_candidate(&mut self) -> Option<PossibleJump> {
        let total_weight: i64 = self
            .jump_candidates
            .iter()
            .map(|candidate| i64::from(candidate.weight))
            .sum();
        if total_weight <= 0 {
            return None;
        }

        let mut selection = rand::random_range(0..total_weight);
        let index = self.jump_candidates.iter().position(|candidate| {
            selection -= i64::from(candidate.weight);
            selection < 0
        })?;
        Some(self.jump_candidates.remove(index))
    }

    fn is_acceptable_landing_position(&self, body: &E, target_pos: BlockPos) -> bool {
        let body_pos = body.block_position();
        if body_pos.x() == target_pos.x() && body_pos.z() == target_pos.z() {
            return false;
        }
        (self.acceptable_landing_spot)(body, target_pos)
    }

    fn calculate_optimal_jump_vector(&self, body: &E, target_pos: DVec3) -> Option<DVec3> {
        let mut allowed_angles = ALLOWED_ANGLES;
        allowed_angles.shuffle(&mut rand::rng());
        let jump_strength = body
            .attributes()
            .lock()
            .required_value(vanilla_attributes::JUMP_STRENGTH);
        let max_jump_velocity =
            (jump_strength * f64::from(self.max_jump_velocity_multiplier)) as f32;

        allowed_angles.into_iter().find_map(|angle| {
            LongJumpUtil::calculate_jump_vector_for_angle(
                body,
                target_pos,
                max_jump_velocity,
                angle,
                true,
            )
        })
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for LongJumpToRandomPos<E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let body = ctx.body;
        let can_start = body.on_ground()
            && !body.is_in_water()
            && !body.is_in_lava()
            && ctx.world.get_block_state(body.block_position()).get_block()
                != &vanilla_blocks::HONEY_BLOCK;
        if !can_start {
            ctx.brain().set_memory(
                &memory::LONG_JUMP_COOLDOWN_TICKS,
                self.sample_cooldown() / 2,
            );
        }
        can_start
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let body = ctx.body;
        let is_valid = self
            .initial_position
            .is_some_and(|initial| initial == body.position())
            && self.find_jump_tries > 0
            && !body.is_in_water()
            && (self.chosen_jump.is_some() || !self.jump_candidates.is_empty());
        let brain = ctx.brain();
        if !is_valid && !brain.has_memory_value(&memory::LONG_JUMP_MID_JUMP) {
            brain.set_memory(
                &memory::LONG_JUMP_COOLDOWN_TICKS,
                self.sample_cooldown() / 2,
            );
            brain.erase_memory(&memory::LOOK_TARGET);
        }
        is_valid
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.chosen_jump = None;
        self.find_jump_tries = FIND_JUMP_TRIES;
        self.initial_position = Some(ctx.body.position());
        let mob_pos = ctx.body.block_position();
        self.jump_candidates = BlockPos::between_closed_coords(
            mob_pos.x() - self.max_long_jump_width,
            mob_pos.y() - self.max_long_jump_height,
            mob_pos.z() - self.max_long_jump_width,
            mob_pos.x() + self.max_long_jump_width,
            mob_pos.y() + self.max_long_jump_height,
            mob_pos.z() + self.max_long_jump_width,
        )
        .filter(|pos| *pos != mob_pos)
        .map(|target_pos| PossibleJump {
            target_pos,
            weight: block_pos_distance_sqr(mob_pos, target_pos).ceil() as i32,
        })
        .collect();

        if let Some(preferred) = self.preferred.as_mut() {
            preferred.not_preferred_jump_candidates.clear();
            preferred.currently_wanting_preferred_ones = rand::random::<f32>() < preferred.chance;
        }
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(chosen_jump) = self.chosen_jump else {
            self.find_jump_tries -= 1;
            self.pick_candidate(ctx);
            return;
        };
        if ctx.game_time - self.prepare_jump_start < PREPARE_JUMP_DURATION {
            return;
        }

        let body = ctx.body;
        body.base().set_y_rot(body.y_body_rot());
        body.set_discard_friction(true);
        let original_length = chosen_jump.length();
        let length_with_jump_boost = original_length + f64::from(body.get_jump_boost_power());
        body.set_velocity(chosen_jump * (length_with_jump_boost / original_length));
        ctx.brain().set_memory(&memory::LONG_JUMP_MID_JUMP, true);
        ctx.world.play_sound_at(
            (self.get_jump_sound)(body),
            SoundSource::Neutral,
            body.position(),
            JUMP_VOLUME,
            JUMP_PITCH,
            None,
        );
    }
}

/// Ballistic launch vectors for long jumps (vanilla `LongJumpUtil`).
pub struct LongJumpUtil;

impl LongJumpUtil {
    /// The launch velocity reaching `target_pos` at `angle` degrees, if it stays within
    /// `max_jump_velocity` and, when `check_collision` is set, the arc is clear.
    pub fn calculate_jump_vector_for_angle<E: Mob + ?Sized>(
        body: &E,
        target_pos: DVec3,
        max_jump_velocity: f32,
        angle: i32,
        check_collision: bool,
    ) -> Option<DVec3> {
        let mob_pos = body.position();
        let direction_vector_plane = normalize(DVec3::new(
            target_pos.x - mob_pos.x,
            0.0,
            target_pos.z - mob_pos.z,
        )) * LANDING_INSET;
        let target_position = target_pos - direction_vector_plane;
        let direction_vector = target_position - mob_pos;
        let angrad = angle as f32 * PI / 180.0;
        let xz_ang = direction_vector.z.atan2(direction_vector.x);
        let r2 = (direction_vector - DVec3::new(0.0, direction_vector.y, 0.0)).length_squared();
        let r = r2.sqrt();
        let y = direction_vector.y;
        let g = body.get_gravity();
        let sin2ang = f64::from(2.0 * angrad).sin();
        let cosangsqr = f64::from(angrad).cos().powi(2);
        let sinangrad = f64::from(angrad).sin();
        let cosangrad = f64::from(angrad).cos();
        let sinxz_ang = xz_ang.sin();
        let cosxz_ang = xz_ang.cos();
        let v0sqr = r2 * g / (r * sin2ang - 2.0 * y * cosangsqr);
        if v0sqr < 0.0 {
            return None;
        }

        let v0 = v0sqr.sqrt();
        if v0 > f64::from(max_jump_velocity) {
            return None;
        }

        let v0r = v0 * cosangrad;
        let v0y = v0 * sinangrad;
        if check_collision {
            let samples = (r / v0r).ceil() as i32 * 2;
            let mut ri = 0.0;
            let mut previous_pos: Option<DVec3> = None;
            let dimensions = body.dimensions_for_pose(EntityPose::LongJumping);

            for _ in 0..samples - 1 {
                ri += r / f64::from(samples);
                let yi =
                    sinangrad / cosangrad * ri - ri.powi(2) * g / (2.0 * v0sqr * cosangrad.powi(2));
                let sample_pos = DVec3::new(
                    mob_pos.x + ri * cosxz_ang,
                    mob_pos.y + yi,
                    mob_pos.z + ri * sinxz_ang,
                );
                if let Some(previous) = previous_pos
                    && !Self::is_clear_transition(body, dimensions, previous, sample_pos)
                {
                    return None;
                }
                previous_pos = Some(sample_pos);
            }
        }

        Some(DVec3::new(v0r * cosxz_ang, v0y, v0r * sinxz_ang) * f64::from(LAUNCH_VELOCITY_SCALE))
    }

    fn is_clear_transition<E: Mob + ?Sized>(
        body: &E,
        dimensions: EntityDimensions,
        position1: DVec3,
        position2: DVec3,
    ) -> bool {
        let Some(world) = body.level() else {
            return false;
        };
        let direction = position2 - position1;
        let min_dimension = f64::from(dimensions.width.min(dimensions.height));
        let checks = (direction.length() / min_dimension).ceil() as i32;
        let normalized_direction = normalize(direction);
        let mut next_point_to_check = position1;
        let collisions = WorldCollisionProvider::for_entity(&world, body.as_entity_event_source());

        for check in 0..checks {
            next_point_to_check = if check == checks - 1 {
                position2
            } else {
                next_point_to_check
                    + normalized_direction
                        * (min_dimension * f64::from(COLLISION_SAMPLE_STEP_SCALE))
            };
            let aabb = WorldAabb::entity_box(
                next_point_to_check.x,
                next_point_to_check.y,
                next_point_to_check.z,
                f64::from(dimensions.half_width()),
                f64::from(dimensions.height),
            );
            if collisions.has_entity_context_collision(
                aabb,
                body.position().y,
                body.is_descending(),
            ) {
                return false;
            }
        }
        true
    }
}
