//! Vanilla `AbstractFish`: water animals that swim at random, flop on land and fit in a
//! bucket.

use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::sound_event::SoundEventRef;
use steel_utils::nbt::NbtValueInput as _;

use crate::entity::ai::goal::{AvoidEntityGoal, FishSwimGoal, PanicGoal};
use crate::entity::{Bucketable, LivingEntity, MobBase, MoverType, SharedEntity, WaterAnimal};
use crate::physics::MoveResult;

/// Vanilla `AbstractFish.getMaxSpawnClusterSize`, also the default school size.
pub(crate) const FISH_MAX_SPAWN_CLUSTER_SIZE: i32 = 8;
const FROM_BUCKET_TAG: &str = "FromBucket";
const PANIC_GOAL_PRIORITY: i32 = 0;
const PANIC_GOAL_SPEED: f64 = 1.25;
const AVOID_PLAYER_GOAL_PRIORITY: i32 = 2;
const AVOID_PLAYER_DISTANCE: f32 = 8.0;
const AVOID_PLAYER_WALK_SPEED: f64 = 1.6;
const AVOID_PLAYER_SPRINT_SPEED: f64 = 1.4;
const SWIM_GOAL_PRIORITY: i32 = 4;
/// Vanilla `AbstractFish.travelInWater` swim acceleration.
const WATER_TRAVEL_SPEED: f32 = 0.01;
const WATER_TRAVEL_DRAG: f64 = 0.9;
/// Sinking per tick while the fish has no target.
const IDLE_SINK_SPEED: f64 = 0.005;
/// Upward and sideways kick of a fish flopping on land.
const FLOP_UP_SPEED: f32 = 0.4;
const FLOP_SIDEWAYS_SPEED: f32 = 0.05;

/// Vanilla `AbstractFish.registerGoals`' `AvoidEntityGoal` filter: fish flee players that
/// are not spectating.
pub(crate) fn avoids(target: &dyn LivingEntity) -> bool {
    target.as_player().is_some() && !target.is_spectator()
}

/// A fish (vanilla `AbstractFish`).
///
/// Concrete fish delegate their hooks to the provided `fish_` methods here.
pub trait AbstractFish: WaterAnimal + Bucketable {
    /// The sound of flopping on land.
    fn flop_sound(&self) -> SoundEventRef;

    /// Whether the random swim goal may run.
    fn can_random_swim(&self) -> bool {
        true
    }

    /// Registers the goals every fish has (vanilla `AbstractFish.registerGoals`).
    fn register_fish_goals(mob_base: &MobBase)
    where
        Self: Sized,
    {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(PANIC_GOAL_PRIORITY, PanicGoal::new(PANIC_GOAL_SPEED));
        goal_selector.add_goal(
            AVOID_PLAYER_GOAL_PRIORITY,
            AvoidEntityGoal::with_selector(
                AVOID_PLAYER_DISTANCE,
                AVOID_PLAYER_WALK_SPEED,
                AVOID_PLAYER_SPRINT_SPEED,
                |target, _| avoids(target),
            ),
        );
        goal_selector.add_goal(SWIM_GOAL_PRIORITY, FishSwimGoal::new());
    }

    /// The start of vanilla `AbstractFish.aiStep`: a fish on dry ground flops around.
    fn flop_on_land(&self) {
        if self.is_in_water() || !self.on_ground() || !self.vertical_collision() {
            return;
        }
        let sideways = || f64::from((rand::random::<f32>() * 2.0 - 1.0) * FLOP_SIDEWAYS_SPEED);
        self.set_velocity(
            self.velocity() + DVec3::new(sideways(), f64::from(FLOP_UP_SPEED), sideways()),
        );
        self.set_on_ground(false);
        self.mark_velocity_sync();
        self.make_sound(Some(self.flop_sound()));
    }

    /// Vanilla `AbstractFish.travelInWater`.
    fn fish_travel_in_water(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        self.move_relative(WATER_TRAVEL_SPEED, input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * WATER_TRAVEL_DRAG);
        if self.target().is_none() {
            self.set_velocity(self.velocity() - DVec3::new(0.0, IDLE_SINK_SPEED, 0.0));
        }
        result
    }

    /// Vanilla `AbstractFish.addAdditionalSaveData`.
    fn save_fish(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert(FROM_BUCKET_TAG, self.from_bucket());
    }

    /// Vanilla `AbstractFish.readAdditionalSaveData`.
    fn load_fish(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_from_bucket(
            nbt.byte_value(FROM_BUCKET_TAG)
                .is_some_and(|value| value != 0),
        );
    }

    /// Vanilla `AbstractFish.requiresCustomPersistence`: bucketed fish never despawn.
    fn fish_requires_custom_persistence(&self) -> bool {
        self.is_passenger() || self.is_leashed() || self.from_bucket()
    }

    /// Vanilla `AbstractFish.removeWhenFarAway`.
    fn fish_remove_when_far_away(&self) -> bool {
        !self.from_bucket() && self.custom_name().is_none()
    }
}
