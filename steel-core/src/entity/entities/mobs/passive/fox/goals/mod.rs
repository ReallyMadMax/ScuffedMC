//! Vanilla `Fox`'s goals: its own inner classes, and its variants of shared goals.

mod foraging;
mod hunting;
mod resting;
mod wrappers;

use steel_utils::Downcast as _;

use super::FoxEntity;
use crate::entity::ai::goal::{
    ClimbOnTopOfPowderSnowGoal, LeapAtTargetGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::{MobBase, PathfinderMob};
pub(super) use foraging::{FoxEatBerriesGoal, FoxSearchForItemsGoal};
pub(super) use hunting::{
    DefendTrustedTargetGoal, FaceplantGoal, FoxMeleeAttackGoal, FoxPounceGoal, StalkPreyGoal,
};
pub(super) use resting::{PerchAndSearchGoal, SeekShelterGoal, SleepGoal};
pub(super) use wrappers::{
    FoxAvoidEntityGoal, FoxBreedGoal, FoxFloatGoal, FoxFollowParentGoal, FoxLookAtPlayerGoal,
    FoxPanicGoal, FoxStrollThroughVillageGoal,
};

/// Vanilla `Fox.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 0;
const CLIMB_POWDER_SNOW_PRIORITY: i32 = 0;
const FACEPLANT_PRIORITY: i32 = 1;
const PANIC_PRIORITY: i32 = 2;
const PANIC_SPEED: f64 = 2.2;
const BREED_PRIORITY: i32 = 3;
const BREED_SPEED: f64 = 1.0;
const AVOID_PRIORITY: i32 = 4;
const STALK_PRIORITY: i32 = 5;
const POUNCE_PRIORITY: i32 = 6;
const SEEK_SHELTER_PRIORITY: i32 = 6;
const SEEK_SHELTER_SPEED: f64 = 1.25;
const MELEE_PRIORITY: i32 = 7;
const SLEEP_PRIORITY: i32 = 7;
const FOLLOW_PARENT_PRIORITY: i32 = 8;
const FOLLOW_PARENT_SPEED: f64 = 1.25;
const STROLL_THROUGH_VILLAGE_PRIORITY: i32 = 9;
const EAT_BERRIES_PRIORITY: i32 = 10;
const LEAP_PRIORITY: i32 = 10;
const LEAP_HEIGHT: f32 = 0.4;
const STROLL_PRIORITY: i32 = 11;
const STROLL_SPEED: f64 = 1.0;
const SEARCH_FOR_ITEMS_PRIORITY: i32 = 11;
const LOOK_AT_PLAYER_PRIORITY: i32 = 12;
const PERCH_PRIORITY: i32 = 13;
const DEFEND_TRUSTED_PRIORITY: i32 = 3;

fn fox(mob: &dyn PathfinderMob) -> Option<&FoxEntity> {
    mob.downcast_ref::<FoxEntity>()
}

/// Vanilla `Fox.registerGoals`, but for the prey goals `setTargetGoals` adds later.
pub(super) fn register_goals(mob_base: &MobBase) {
    {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(FLOAT_PRIORITY, FoxFloatGoal::new(mob_base));
        goal_selector.add_goal(
            CLIMB_POWDER_SNOW_PRIORITY,
            ClimbOnTopOfPowderSnowGoal::new(),
        );
        goal_selector.add_goal(FACEPLANT_PRIORITY, FaceplantGoal::new());
        goal_selector.add_goal(PANIC_PRIORITY, FoxPanicGoal::new(PANIC_SPEED));
        goal_selector.add_goal(BREED_PRIORITY, FoxBreedGoal::new(BREED_SPEED));
        goal_selector.add_goal(AVOID_PRIORITY, FoxAvoidEntityGoal::players());
        goal_selector.add_goal(AVOID_PRIORITY, FoxAvoidEntityGoal::wolves());
        goal_selector.add_goal(AVOID_PRIORITY, FoxAvoidEntityGoal::polar_bears());
        goal_selector.add_goal(STALK_PRIORITY, StalkPreyGoal::new());
        goal_selector.add_goal(POUNCE_PRIORITY, FoxPounceGoal::new());
        goal_selector.add_goal(
            SEEK_SHELTER_PRIORITY,
            SeekShelterGoal::new(SEEK_SHELTER_SPEED),
        );
        goal_selector.add_goal(MELEE_PRIORITY, FoxMeleeAttackGoal::new());
        goal_selector.add_goal(SLEEP_PRIORITY, SleepGoal::new());
        goal_selector.add_goal(
            FOLLOW_PARENT_PRIORITY,
            FoxFollowParentGoal::new(FOLLOW_PARENT_SPEED),
        );
        goal_selector.add_goal(
            STROLL_THROUGH_VILLAGE_PRIORITY,
            FoxStrollThroughVillageGoal::new(),
        );
        goal_selector.add_goal(EAT_BERRIES_PRIORITY, FoxEatBerriesGoal::new());
        goal_selector.add_goal(LEAP_PRIORITY, LeapAtTargetGoal::new(LEAP_HEIGHT));
        goal_selector.add_goal(
            STROLL_PRIORITY,
            WaterAvoidingRandomStrollGoal::new(STROLL_SPEED),
        );
        goal_selector.add_goal(SEARCH_FOR_ITEMS_PRIORITY, FoxSearchForItemsGoal::new());
        goal_selector.add_goal(LOOK_AT_PLAYER_PRIORITY, FoxLookAtPlayerGoal::new());
        goal_selector.add_goal(PERCH_PRIORITY, PerchAndSearchGoal::new());
    }
    mob_base
        .target_selector()
        .lock()
        .add_goal(DEFEND_TRUSTED_PRIORITY, DefendTrustedTargetGoal::new());
}
