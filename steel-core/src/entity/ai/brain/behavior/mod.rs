//! Brain behaviors (vanilla `world/entity/ai/behavior`).
//!
//! [`BehaviorControl`] is vanilla's interface; [`Behavior`] is its abstract base
//! class with entry conditions and a randomized time limit, whose overridable
//! methods are the [`BehaviorHooks`] trait. Declarative one-shot behaviors are
//! built with [`BehaviorBuilder`].

mod animal_make_love;
mod animal_panic;
mod baby_follow_adult;
mod back_up_if_too_close;
mod become_passive_if_memory_present;
mod before_start;
mod charge_attack;
mod copy_memory_with_expiry;
mod count_down_cooldown_ticks;
mod croak;
mod crossbow_attack;
mod declarative;
mod dismount_or_skip_mounting;
mod do_nothing;
mod erase_memory_if;
mod follow_temptation;
mod force_unmount;
mod gate;
mod go_and_give_items_to_target;
mod go_to_target_location;
mod go_to_wanted_item;
mod interact_with_door;
mod long_jump_mid_jump;
mod long_jump_to_random_pos;
mod look_at_target_sink;
mod melee_attack;
mod mount;
mod move_to_target_sink;
mod only_start_if;
mod position_tracker;
mod prepare_ram_nearest_target;
mod ram_target;
mod random_look_around;
mod random_stroll;
mod set_entity_look_target;
mod set_entity_look_target_sometimes;
mod set_walk_target_from_attack_target;
mod set_walk_target_from_look_target;
mod spear;
mod start_attacking;
mod start_celebrating_if_target_dead;
mod stay_close_to_target;
mod stop_attacking_if_target_invalid;
mod stop_being_angry_if_target_dead;
mod swim;
mod transport_items_between_containers;
mod try_find_land;
mod try_find_land_near_liquid;
mod try_find_liquid;
mod try_lay_spawn_on_fluid_near_land;
mod utils;
// Villager behaviors (slot3).
mod acquire_poi;
mod go_to_closest_village;
mod inside_brownian_walk;
mod interact_with;
mod jump_on_bed;
mod locate_hiding_place;
mod move_to_sky_seeing_spot;
mod play_tag_with_other_kids;
mod react_to_bell;
mod ring_bell;
mod set_closest_home_as_walk_target;
mod set_hidden_state;
mod set_look_and_interact;
mod set_walk_target_away_from;
mod set_walk_target_from_block_memory;
mod sleep_in_bed;
mod socialize_at_bell;
mod stroll_around_poi;
mod stroll_to_poi;
mod stroll_to_poi_list;
mod trigger_gate;
mod update_activity_from_schedule;
mod validate_nearby_poi;
mod village_bound_random_stroll;
mod wake_up;

use std::sync::Arc;

pub use animal_make_love::AnimalMakeLove;
pub use animal_panic::AnimalPanic;
pub use baby_follow_adult::BabyFollowAdult;
pub use back_up_if_too_close::BackUpIfTooClose;
pub use become_passive_if_memory_present::BecomePassiveIfMemoryPresent;
pub use before_start::BeforeStart;
pub use charge_attack::ChargeAttack;
pub use copy_memory_with_expiry::CopyMemoryWithExpiry;
pub use count_down_cooldown_ticks::CountDownCooldownTicks;
pub use croak::Croak;
pub use crossbow_attack::CrossbowAttack;
pub use declarative::{BehaviorBuilder, MemoryCondition, absent, present, registered};
pub use dismount_or_skip_mounting::DismountOrSkipMounting;
pub use do_nothing::DoNothing;
pub use erase_memory_if::EraseMemoryIf;
pub use follow_temptation::FollowTemptation;
pub use force_unmount::ForceUnmount;
pub use gate::{GateBehavior, OrderPolicy, RunningPolicy};
pub use go_and_give_items_to_target::GoAndGiveItemsToTarget;
pub use go_to_target_location::GoToTargetLocation;
pub use go_to_wanted_item::GoToWantedItem;
pub use interact_with_door::InteractWithDoor;
pub use long_jump_mid_jump::LongJumpMidJump;
pub use long_jump_to_random_pos::{LongJumpToRandomPos, LongJumpUtil};
pub use look_at_target_sink::LookAtTargetSink;
pub use melee_attack::MeleeAttack;
pub use mount::Mount;
pub use move_to_target_sink::MoveToTargetSink;
pub use only_start_if::OnlyStartIf;
pub use position_tracker::{BlockPosTracker, EntityTracker, PositionTracker};
pub use prepare_ram_nearest_target::PrepareRamNearestTarget;
pub use ram_target::RamTarget;
pub use random_look_around::RandomLookAround;
pub use random_stroll::RandomStroll;
pub use set_entity_look_target::SetEntityLookTarget;
pub use set_entity_look_target_sometimes::SetEntityLookTargetSometimes;
pub use set_walk_target_from_attack_target::SetWalkTargetFromAttackTargetIfTargetOutOfReach;
pub use set_walk_target_from_look_target::SetWalkTargetFromLookTarget;
pub use spear::{SpearApproach, SpearAttack, SpearRetreat};
pub use start_attacking::StartAttacking;
pub use start_celebrating_if_target_dead::StartCelebratingIfTargetDead;
pub use stay_close_to_target::StayCloseToTarget;
pub use stop_attacking_if_target_invalid::StopAttackingIfTargetInvalid;
pub use stop_being_angry_if_target_dead::StopBeingAngryIfTargetDead;
pub use swim::Swim;
pub use transport_items_between_containers::{
    ContainerInteractionState, OnTargetReachedInteraction, TARGET_INTERACTION_TIME,
    TransportItemTarget, TransportItemsBetweenContainers, TransportItemsConfig,
};
pub use try_find_land::TryFindLand;
pub use try_find_land_near_liquid::TryFindLandNearLiquid;
pub use try_find_liquid::TryFindLiquid;
pub use try_lay_spawn_on_fluid_near_land::TryLaySpawnOnFluidNearLand;
pub use utils::BehaviorUtils;
// Villager behavior exports, group A (POI and walking).
pub use acquire_poi::AcquirePoi;
pub use go_to_closest_village::GoToClosestVillage;
pub use inside_brownian_walk::InsideBrownianWalk;
pub use locate_hiding_place::LocateHidingPlace;
pub use move_to_sky_seeing_spot::MoveToSkySeeingSpot;
pub use set_closest_home_as_walk_target::SetClosestHomeAsWalkTarget;
pub use set_walk_target_away_from::SetWalkTargetAwayFrom;
pub use set_walk_target_from_block_memory::SetWalkTargetFromBlockMemory;
pub use stroll_around_poi::StrollAroundPoi;
pub use stroll_to_poi::StrollToPoi;
pub use stroll_to_poi_list::StrollToPoiList;
pub use validate_nearby_poi::ValidateNearbyPoi;
pub use village_bound_random_stroll::VillageBoundRandomStroll;
#[cfg(test)]
mod poi_walk_test_fixture;
// End of group A exports.
// Villager behavior exports, group B (rest, meet, social).
pub use interact_with::InteractWith;
pub use jump_on_bed::JumpOnBed;
pub use play_tag_with_other_kids::PlayTagWithOtherKids;
pub use react_to_bell::ReactToBell;
pub use ring_bell::RingBell;
pub use set_hidden_state::SetHiddenState;
pub use set_look_and_interact::SetLookAndInteract;
pub use sleep_in_bed::SleepInBed;
pub use socialize_at_bell::SocializeAtBell;
pub use trigger_gate::TriggerGate;
pub use update_activity_from_schedule::UpdateActivityFromSchedule;
pub use wake_up::WakeUp;
// End of group B exports.

use super::Brain;
use super::memory::{MemoryKey, MemoryStatus};
use crate::entity::{LivingEntity, SharedEntity};
use crate::world::World;

/// Whether a behavior is running (vanilla `Behavior.Status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorStatus {
    Stopped,
    Running,
}

/// The arguments vanilla passes to every behavior call (`level, body, timestamp`).
///
/// `entity` is `body`'s own shared allocation, which Steel needs wherever vanilla
/// passes the body as an attacker or damage source.
pub struct BehaviorContext<'a, E: ?Sized> {
    pub world: &'a Arc<World>,
    pub body: &'a E,
    pub entity: &'a SharedEntity,
    pub game_time: i64,
}

impl<E: ?Sized> Clone for BehaviorContext<'_, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E: ?Sized> Copy for BehaviorContext<'_, E> {}

impl<E: LivingEntity + ?Sized> BehaviorContext<'_, E> {
    /// The body's brain.
    #[must_use]
    pub fn brain(&self) -> &Brain {
        self.body.living_base().brain()
    }
}

/// A brain behavior (vanilla `BehaviorControl`).
pub trait BehaviorControl<E: ?Sized>: Send + Sync {
    fn status(&self) -> BehaviorStatus;

    /// The memories this behavior reads or writes; the brain registers them.
    fn required_memories(&self) -> Vec<MemoryKey>;

    /// Starts the behavior if it may run now, returning whether it started.
    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool;

    /// Ticks the running behavior, or stops it once it may no longer run.
    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>);

    /// Stops the running behavior.
    fn do_stop(&mut self, ctx: &BehaviorContext<'_, E>);
}

/// The overridable methods of vanilla's abstract `Behavior`.
pub trait BehaviorHooks<E: ?Sized>: Send + Sync {
    fn check_extra_start_conditions(&mut self, _ctx: &BehaviorContext<'_, E>) -> bool {
        true
    }

    fn start(&mut self, _ctx: &BehaviorContext<'_, E>) {}

    fn tick(&mut self, _ctx: &BehaviorContext<'_, E>) {}

    fn stop(&mut self, _ctx: &BehaviorContext<'_, E>) {}

    /// Like [`Self::stop`], also told whether the run passed its time limit, which
    /// vanilla behaviors check with `timedOut(timestamp)` while stopping.
    fn stop_with_timeout(&mut self, ctx: &BehaviorContext<'_, E>, timed_out: bool) {
        let _ = timed_out;
        self.stop(ctx);
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, E>) -> bool {
        false
    }

    /// Whether the behavior ran past `end_timestamp`.
    fn timed_out(&self, end_timestamp: i64, timestamp: i64) -> bool {
        timestamp > end_timestamp
    }
}

/// A behavior with memory entry conditions and a randomized time limit
/// (vanilla `Behavior`).
pub struct Behavior<B> {
    hooks: B,
    entry_condition: Vec<(MemoryKey, MemoryStatus)>,
    status: BehaviorStatus,
    end_timestamp: i64,
    min_duration: i32,
    max_duration: i32,
}

impl<B> Behavior<B> {
    /// Vanilla `Behavior.DEFAULT_DURATION`, in ticks.
    pub const DEFAULT_DURATION: i32 = 60;

    /// A behavior that times out after [`Self::DEFAULT_DURATION`] ticks.
    #[must_use]
    pub const fn new(entry_condition: Vec<(MemoryKey, MemoryStatus)>, hooks: B) -> Self {
        Self::with_duration(entry_condition, Self::DEFAULT_DURATION, hooks)
    }

    /// A behavior that times out after `duration` ticks.
    #[must_use]
    pub const fn with_duration(
        entry_condition: Vec<(MemoryKey, MemoryStatus)>,
        duration: i32,
        hooks: B,
    ) -> Self {
        Self::with_duration_range(entry_condition, duration, duration, hooks)
    }

    /// A behavior that times out after a uniformly chosen
    /// `min_duration..=max_duration` ticks.
    #[must_use]
    pub const fn with_duration_range(
        entry_condition: Vec<(MemoryKey, MemoryStatus)>,
        min_duration: i32,
        max_duration: i32,
        hooks: B,
    ) -> Self {
        Self {
            hooks,
            entry_condition,
            status: BehaviorStatus::Stopped,
            end_timestamp: 0,
            min_duration,
            max_duration,
        }
    }

    /// The behavior-specific logic.
    #[must_use]
    pub const fn hooks(&self) -> &B {
        &self.hooks
    }

    /// Runs `hook` ahead of every start, as vanilla's anonymous subclasses do when
    /// they override `start` to do more work before `super.start`.
    #[must_use]
    pub fn before_start<E: ?Sized>(
        self,
        hook: fn(&BehaviorContext<'_, E>),
    ) -> Behavior<BeforeStart<B, E>> {
        Behavior {
            hooks: BeforeStart::new(self.hooks, hook),
            entry_condition: self.entry_condition,
            status: self.status,
            end_timestamp: self.end_timestamp,
            min_duration: self.min_duration,
            max_duration: self.max_duration,
        }
    }

    /// Wraps the hooks in `wrap`, keeping the entry conditions and time limit, as
    /// vanilla's subclasses do when they override hooks and call `super`.
    #[must_use]
    pub fn wrap_hooks<W>(self, wrap: impl FnOnce(B) -> W) -> Behavior<W> {
        Behavior {
            hooks: wrap(self.hooks),
            entry_condition: self.entry_condition,
            status: self.status,
            end_timestamp: self.end_timestamp,
            min_duration: self.min_duration,
            max_duration: self.max_duration,
        }
    }

    /// Refuses to start unless `predicate` holds for the body, checked before the
    /// behavior's own start conditions, as vanilla's anonymous subclasses do when they
    /// override `checkExtraStartConditions` to refuse before `super`.
    #[must_use]
    pub fn only_start_if<E: ?Sized>(
        self,
        predicate: fn(&E) -> bool,
    ) -> Behavior<OnlyStartIf<B, E>> {
        Behavior {
            hooks: OnlyStartIf::new(self.hooks, predicate),
            entry_condition: self.entry_condition,
            status: self.status,
            end_timestamp: self.end_timestamp,
            min_duration: self.min_duration,
            max_duration: self.max_duration,
        }
    }
}

impl<E: LivingEntity + ?Sized, B: BehaviorHooks<E>> BehaviorControl<E> for Behavior<B> {
    fn status(&self) -> BehaviorStatus {
        self.status
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        self.entry_condition
            .iter()
            .map(|(memory, _)| *memory)
            .collect()
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        if !ctx.brain().check_memories(&self.entry_condition)
            || !self.hooks.check_extra_start_conditions(ctx)
        {
            return false;
        }

        self.status = BehaviorStatus::Running;
        let duration =
            self.min_duration + rand::random_range(0..self.max_duration + 1 - self.min_duration);
        self.end_timestamp = ctx.game_time + i64::from(duration);
        self.hooks.start(ctx);
        true
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        if !self.hooks.timed_out(self.end_timestamp, ctx.game_time) && self.hooks.can_still_use(ctx)
        {
            self.hooks.tick(ctx);
        } else {
            self.do_stop(ctx);
        }
    }

    fn do_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.status = BehaviorStatus::Stopped;
        let timed_out = self.hooks.timed_out(self.end_timestamp, ctx.game_time);
        self.hooks.stop_with_timeout(ctx, timed_out);
    }
}
