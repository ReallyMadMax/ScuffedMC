//! Vanilla `ShootTongue`: the frog's tongue attack.

use steel_math::vector::normalize;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_data::EntityPose;
use steel_registry::sound_event::SoundEventRef;

use super::FrogEntity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, MemoryStatus, UuidList, WalkTarget,
};
use crate::entity::{Entity, LivingEntity, Mob, PathfinderMob, RemovalReason};

/// Vanilla `ShootTongue.TIME_OUT_DURATION`, in ticks.
pub const TIME_OUT_DURATION: i32 = 100;
/// Vanilla `ShootTongue.CATCH_ANIMATION_DURATION`, in ticks.
pub const CATCH_ANIMATION_DURATION: i32 = 6;
/// Vanilla `ShootTongue.TONGUE_ANIMATION_DURATION`, in ticks.
pub const TONGUE_ANIMATION_DURATION: i32 = 10;
/// Targets closer than this, in blocks, are within tongue reach.
const EATING_DISTANCE: f32 = 1.75;
/// Speed a caught target is pulled towards the frog.
const EATING_MOVEMENT_FACTOR: f64 = 0.75;
/// Brain ticks an unreachable target stays remembered.
pub const UNREACHABLE_TONGUE_TARGETS_COOLDOWN_DURATION: i64 = 100;
/// How many unreachable targets a frog remembers.
pub const MAX_UNREACHABLE_TONGUE_TARGETS_IN_MEMORY: usize = 5;
/// Ticks between walk target refreshes while closing in.
const RECALCULATE_PATH_INTERVAL: i32 = 10;
const WALK_TARGET_SPEED: f32 = 2.0;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;
const SOUND_VOLUME: f32 = 2.0;
const SOUND_PITCH: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    MoveToTarget,
    CatchAnimation,
    EatAnimation,
    Done,
}

/// Walks up to a target the frog can eat, catches it with the tongue and eats it.
pub struct ShootTongue {
    eat_animation_timer: i32,
    calculate_path_counter: i32,
    tongue_sound: SoundEventRef,
    eat_sound: SoundEventRef,
    state: State,
}

impl ShootTongue {
    #[must_use]
    pub fn new(tongue_sound: SoundEventRef, eat_sound: SoundEventRef) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
            ],
            TIME_OUT_DURATION,
            Self {
                eat_animation_timer: 0,
                calculate_path_counter: 0,
                tongue_sound,
                eat_sound,
                state: State::Done,
            },
        )
    }

    fn can_pathfind_to_target(body: &FrogEntity, target: &LivingEntityHandle) -> bool {
        body.create_path_to(target.block_position(), 0)
            .is_some_and(|path| path.dist_to_target() < EATING_DISTANCE)
    }

    fn add_unreachable_target_to_memory(body: &FrogEntity, target: &LivingEntityHandle) {
        let brain = body.living_base().brain();
        let mut unreachable: UuidList = brain
            .get_memory(&memory::UNREACHABLE_TONGUE_TARGETS)
            .unwrap_or_default();
        let uuid = target.uuid();
        let should_add = !unreachable.contains(&uuid);
        if unreachable.len() == MAX_UNREACHABLE_TONGUE_TARGETS_IN_MEMORY && should_add {
            let _ = unreachable.remove_first();
        }
        if should_add {
            unreachable.push(uuid);
        }
        brain.set_memory_with_expiry(
            &memory::UNREACHABLE_TONGUE_TARGETS,
            unreachable,
            UNREACHABLE_TONGUE_TARGETS_COOLDOWN_DURATION,
        );
    }

    fn walk_to(body: &FrogEntity, target: &LivingEntityHandle) {
        body.living_base().brain().set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_position(
                target.position(),
                WALK_TARGET_SPEED,
                WALK_TARGET_CLOSE_ENOUGH_DIST,
            ),
        );
    }

    fn play_sound(ctx: &BehaviorContext<'_, FrogEntity>, sound: SoundEventRef) {
        ctx.world.play_sound_at(
            sound,
            SoundSource::Neutral,
            ctx.body.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
    }

    fn eat_entity(&self, ctx: &BehaviorContext<'_, FrogEntity>) {
        Self::play_sound(ctx, self.eat_sound);
        let Some(target) = ctx.body.tongue_target() else {
            return;
        };
        if !target.is_alive() {
            return;
        }
        let _hurt = ctx.body.do_hurt_target(ctx.entity, ctx.world, &target);
        if !target.is_alive() {
            target.set_removed(RemovalReason::Killed);
        }
    }
}

impl BehaviorHooks<FrogEntity> for ShootTongue {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, FrogEntity>) -> bool {
        let body = ctx.body;
        let Some(target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return false;
        };
        let can_pathfind_to_target = Self::can_pathfind_to_target(body, &target);
        if !can_pathfind_to_target {
            ctx.brain().erase_memory(&memory::ATTACK_TARGET);
            Self::add_unreachable_target_to_memory(body, &target);
        }

        can_pathfind_to_target
            && body.pose() != EntityPose::Croaking
            && target.living().is_some_and(FrogEntity::can_eat)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, FrogEntity>) -> bool {
        let brain = ctx.brain();
        brain.has_memory_value(&memory::ATTACK_TARGET)
            && self.state != State::Done
            && !brain.has_memory_value(&memory::IS_PANICKING)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, FrogEntity>) {
        let Some(target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        BehaviorUtils::look_at_entity(ctx.body, target.entity());
        ctx.body.set_tongue_target(&**target.entity());
        Self::walk_to(ctx.body, &target);
        self.calculate_path_counter = RECALCULATE_PATH_INTERVAL;
        self.state = State::MoveToTarget;
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, FrogEntity>) {
        ctx.brain().erase_memory(&memory::ATTACK_TARGET);
        ctx.body.erase_tongue_target();
        ctx.body.set_pose(EntityPose::Standing);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, FrogEntity>) {
        let Some(target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        ctx.body.set_tongue_target(&**target.entity());
        match self.state {
            State::MoveToTarget => {
                let distance = target.position().distance(ctx.body.position()) as f32;
                if distance < EATING_DISTANCE {
                    Self::play_sound(ctx, self.tongue_sound);
                    ctx.body.set_pose(EntityPose::UsingTongue);
                    let pull = normalize(ctx.body.position() - target.position());
                    target.set_velocity(pull * EATING_MOVEMENT_FACTOR);
                    self.eat_animation_timer = 0;
                    self.state = State::CatchAnimation;
                } else if self.calculate_path_counter <= 0 {
                    Self::walk_to(ctx.body, &target);
                    self.calculate_path_counter = RECALCULATE_PATH_INTERVAL;
                } else {
                    self.calculate_path_counter -= 1;
                }
            }
            State::CatchAnimation => {
                let timer = self.eat_animation_timer;
                self.eat_animation_timer += 1;
                if timer >= CATCH_ANIMATION_DURATION {
                    self.state = State::EatAnimation;
                    self.eat_entity(ctx);
                }
            }
            State::EatAnimation => {
                if self.eat_animation_timer >= TONGUE_ANIMATION_DURATION {
                    self.state = State::Done;
                } else {
                    self.eat_animation_timer += 1;
                }
            }
            State::Done => {}
        }
    }
}
