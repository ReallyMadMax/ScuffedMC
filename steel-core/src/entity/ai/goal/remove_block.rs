//! Vanilla `RemoveBlockGoal`: a mob walks to a nearby block of one kind, stomps on it
//! for three seconds and destroys it (zombies trampling turtle eggs).

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack_template::ItemStackTemplate;
use steel_registry::particle_type::{ItemParticleOption, ParticleData};
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{vanilla_items, vanilla_particle_types};
use steel_utils::BlockPos;
use steel_utils::random::Random as _;

use super::move_to_block::MoveToBlockGoal;
use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{PathfinderMob, SharedEntity};
use crate::world::{LevelReader as _, World};

/// Blocks searched around the mob.
const SEARCH_RANGE: i32 = 24;
/// Vanilla `WAIT_AFTER_BLOCK_FOUND`: ticks before searching again after a find.
const WAIT_AFTER_BLOCK_FOUND: i32 = 20;
/// The block breaks after this many ticks on top of it.
const STOMP_TICKS: i32 = 60;
/// The stomping progress sound plays every this many ticks.
const PROGRESS_SOUND_INTERVAL: i32 = 6;
const STOMP_VERTICAL_SPEED: f64 = 0.3;
const STOMP_PARTICLE_HEIGHT: f64 = 0.7;
const STOMP_PARTICLE_COUNT: i32 = 3;
const STOMP_PARTICLE_SPREAD: f64 = 0.08;
const STOMP_PARTICLE_SPEED: f64 = 0.15;
const BREAK_PARTICLE_COUNT: i32 = 20;
const BREAK_PARTICLE_SPREAD: f64 = 0.02;
const BREAK_PARTICLE_SPEED: f64 = 0.15;
const BLOCK_CENTER_OFFSET: f64 = 0.5;
/// Vanilla resets the stomper's fall distance to this when the goal stops.
const STOP_FALL_DISTANCE: f64 = 1.0;

/// Sounds a [`RemoveBlockGoal`] subclass plays (vanilla's overridable hooks).
#[derive(Clone, Copy)]
pub(crate) struct RemoveBlockSounds {
    /// Vanilla `playDestroyProgressSound`, while stomping.
    pub destroy_progress: fn(&World, BlockPos),
    /// Vanilla `playBreakSound`, when the block breaks.
    pub break_block: fn(&World, BlockPos),
}

pub(crate) struct RemoveBlockGoal {
    inner: MoveToBlockGoal,
    block_to_remove: BlockRef,
    sounds: RemoveBlockSounds,
    ticks_since_reached_goal: i32,
}

impl RemoveBlockGoal {
    #[must_use]
    pub(crate) fn new(
        block_to_remove: BlockRef,
        speed_modifier: f64,
        vertical_search_range: i32,
        accepted_distance: f64,
        sounds: RemoveBlockSounds,
    ) -> Self {
        let inner = MoveToBlockGoal::with_vertical_search_range(
            speed_modifier,
            SEARCH_RANGE,
            vertical_search_range,
            move |world, pos| Self::is_valid_target(block_to_remove, world, pos),
        )
        .with_accepted_distance(accepted_distance);
        Self {
            inner,
            block_to_remove,
            sounds,
            ticks_since_reached_goal: 0,
        }
    }

    /// The block, loaded, with two blocks of air above it.
    fn is_valid_target(block: BlockRef, world: &World, pos: BlockPos) -> bool {
        world.has_chunk_at(pos)
            && world.get_block_state(pos).get_block() == block
            && world.get_block_state(pos.above()).is_air()
            && world.get_block_state(pos.above().above()).is_air()
    }

    /// The block under or next to the mob, if any.
    fn get_pos_with_block(&self, pos: BlockPos, world: &World) -> Option<BlockPos> {
        let is_block =
            |pos: BlockPos| world.get_block_state(pos).get_block() == self.block_to_remove;
        if is_block(pos) {
            return Some(pos);
        }
        [
            pos.below(),
            pos.west(),
            pos.east(),
            pos.north(),
            pos.south(),
            pos.below().below(),
        ]
        .into_iter()
        .find(|&neighbor| is_block(neighbor))
    }
}

impl Goal for RemoveBlockGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        if !world.get_game_rule(&MOB_GRIEFING) {
            return false;
        }
        let block = self.block_to_remove;
        let found = self
            .inner
            .can_use_with(mob, |world, pos| Self::is_valid_target(block, world, pos));
        if found {
            self.inner
                .set_start_cooldown(reduced_tick_delay(WAIT_AFTER_BLOCK_FOUND));
        }
        found
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        self.ticks_since_reached_goal = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        mob.set_fall_distance(STOP_FALL_DISTANCE);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        let Some(world) = mob.level() else {
            return;
        };
        let Some(eat_pos) = self.get_pos_with_block(mob.block_position(), &world) else {
            return;
        };
        if !self.inner.is_reached_target() {
            return;
        }
        let mut random = runtime_random();
        let center = DVec3::new(
            f64::from(eat_pos.x()) + BLOCK_CENTER_OFFSET,
            f64::from(eat_pos.y()),
            f64::from(eat_pos.z()) + BLOCK_CENTER_OFFSET,
        );
        if self.ticks_since_reached_goal > 0 {
            let movement = mob.velocity();
            mob.set_velocity(DVec3::new(movement.x, STOMP_VERTICAL_SPEED, movement.z));
            let mut spread = || f64::from(random.next_f32() - 0.5) * STOMP_PARTICLE_SPREAD;
            let spread = DVec3::new(spread(), spread(), spread());
            world.send_particles(
                ParticleData::new(
                    &vanilla_particle_types::ITEM,
                    ItemParticleOption::new(ItemStackTemplate::new(&vanilla_items::EGG)),
                ),
                center + DVec3::new(0.0, STOMP_PARTICLE_HEIGHT, 0.0),
                STOMP_PARTICLE_COUNT,
                spread,
                STOMP_PARTICLE_SPEED,
            );
        }

        if self.ticks_since_reached_goal % 2 == 0 {
            let movement = mob.velocity();
            mob.set_velocity(DVec3::new(movement.x, -STOMP_VERTICAL_SPEED, movement.z));
            if self.ticks_since_reached_goal % PROGRESS_SOUND_INTERVAL == 0 {
                (self.sounds.destroy_progress)(&world, self.inner.block_pos());
            }
        }

        if self.ticks_since_reached_goal > STOMP_TICKS {
            world.remove_block(eat_pos, false);
            for _ in 0..BREAK_PARTICLE_COUNT {
                let mut spread = || random.next_gaussian() * BREAK_PARTICLE_SPREAD;
                let spread = DVec3::new(spread(), spread(), spread());
                world.send_particles(
                    ParticleData::simple(&vanilla_particle_types::POOF),
                    center,
                    1,
                    spread,
                    BREAK_PARTICLE_SPEED,
                );
            }
            (self.sounds.break_block)(&world, eat_pos);
        }

        self.ticks_since_reached_goal += 1;
    }
}
