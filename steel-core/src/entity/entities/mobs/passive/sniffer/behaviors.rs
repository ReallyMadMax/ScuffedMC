//! The sniffer's own behaviors (vanilla `SnifferAi`'s nested classes).

use steel_registry::entity_data::SnifferState;

use super::{SnifferAi, SnifferEntity};
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::{AgeableMob, Animal};

/// Vanilla `SnifferAi.SNIFFING_COOLDOWN_TICKS`: brain ticks between digs.
const SNIFFING_COOLDOWN_TICKS: i64 = 9600;
/// Vanilla `SnifferAi.SPEED_MULTIPLIER_WHEN_SNIFFING`.
const SPEED_MULTIPLIER_WHEN_SNIFFING: f32 = 1.25;
/// Ticks a sniffer spends walking to a scented spot before giving up.
const SEARCHING_DURATION: i32 = 600;
/// The scented spot itself has to be reached.
const DIG_WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

type Ctx<'a, 'b> = &'a BehaviorContext<'b, SnifferEntity>;

/// Digs up the spot in front of the head (vanilla `SnifferAi.Digging`).
pub(super) struct Digging;

impl Digging {
    pub(super) fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::SNIFFER_DIGGING.key(), MemoryStatus::ValuePresent),
                (memory::SNIFF_COOLDOWN.key(), MemoryStatus::ValueAbsent),
            ],
            min_duration,
            max_duration,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for Digging {
    fn check_extra_start_conditions(&mut self, ctx: Ctx<'_, '_>) -> bool {
        ctx.body.can_sniff()
    }

    fn can_still_use(&mut self, ctx: Ctx<'_, '_>) -> bool {
        ctx.brain().has_memory_value(&memory::SNIFFER_DIGGING)
            && ctx.body.can_dig()
            && !ctx.body.is_in_love()
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Digging);
    }

    /// Digging that ran its full time starts the cooldown; anything shorter resets.
    fn stop_with_timeout(&mut self, ctx: Ctx<'_, '_>, timed_out: bool) {
        if timed_out {
            ctx.brain().set_memory_with_expiry(
                &memory::SNIFF_COOLDOWN,
                (),
                SNIFFING_COOLDOWN_TICKS,
            );
        } else {
            SnifferAi::reset_sniffing(ctx.body);
        }
    }
}

/// Celebrates a finished dig (vanilla `SnifferAi.FeelingHappy`).
pub(super) struct FeelingHappy;

impl FeelingHappy {
    pub(super) fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![(memory::SNIFFER_HAPPY.key(), MemoryStatus::ValuePresent)],
            min_duration,
            max_duration,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for FeelingHappy {
    fn can_still_use(&mut self, _ctx: Ctx<'_, '_>) -> bool {
        true
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::FeelingHappy);
    }

    fn stop(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Idling);
        ctx.brain().erase_memory(&memory::SNIFFER_HAPPY);
    }
}

/// Rises from a dig once the cooldown started (vanilla `SnifferAi.FinishedDigging`).
pub(super) struct FinishedDigging;

impl FinishedDigging {
    pub(super) fn new(duration: i32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::SNIFFER_DIGGING.key(), MemoryStatus::ValuePresent),
                (memory::SNIFF_COOLDOWN.key(), MemoryStatus::ValuePresent),
            ],
            duration,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for FinishedDigging {
    fn can_still_use(&mut self, ctx: Ctx<'_, '_>) -> bool {
        ctx.brain().has_memory_value(&memory::SNIFFER_DIGGING)
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Rising);
    }

    /// Only a rise that ran its full time marks the ground as explored.
    fn stop_with_timeout(&mut self, ctx: Ctx<'_, '_>, timed_out: bool) {
        ctx.body.transition_to(SnifferState::Idling);
        ctx.body.on_digging_complete(timed_out);
        let brain = ctx.brain();
        brain.erase_memory(&memory::SNIFFER_DIGGING);
        brain.set_memory(&memory::SNIFFER_HAPPY, true);
    }
}

/// Sniffs the air now and then while idle (vanilla `SnifferAi.Scenting`).
pub(super) struct Scenting;

impl Scenting {
    pub(super) fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (memory::SNIFFER_DIGGING.key(), MemoryStatus::ValueAbsent),
                (
                    memory::SNIFFER_SNIFFING_TARGET.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::SNIFFER_HAPPY.key(), MemoryStatus::ValueAbsent),
                (memory::BREED_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            min_duration,
            max_duration,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for Scenting {
    fn check_extra_start_conditions(&mut self, ctx: Ctx<'_, '_>) -> bool {
        !ctx.body.is_tempted()
    }

    fn can_still_use(&mut self, _ctx: Ctx<'_, '_>) -> bool {
        true
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Scenting);
    }

    fn stop(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Idling);
    }
}

/// Walks to the scented spot, then lets the sniffer dig if it may
/// (vanilla `SnifferAi.Searching`).
pub(super) struct Searching;

impl Searching {
    pub(super) fn new() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::WALK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
                (
                    memory::SNIFFER_SNIFFING_TARGET.key(),
                    MemoryStatus::ValuePresent,
                ),
            ],
            SEARCHING_DURATION,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for Searching {
    fn check_extra_start_conditions(&mut self, ctx: Ctx<'_, '_>) -> bool {
        ctx.body.can_sniff()
    }

    /// Searching goes on while the walk target is still the scented spot.
    fn can_still_use(&mut self, ctx: Ctx<'_, '_>) -> bool {
        if !ctx.body.can_sniff() {
            ctx.body.transition_to(SnifferState::Idling);
            return false;
        }

        let brain = ctx.brain();
        let walk_target = brain
            .get_memory(&memory::WALK_TARGET)
            .map(|target| target.target().current_block_position());
        let sniffing_target = brain.get_memory(&memory::SNIFFER_SNIFFING_TARGET);
        walk_target.is_some() && walk_target == sniffing_target
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Searching);
    }

    fn stop(&mut self, ctx: Ctx<'_, '_>) {
        let brain = ctx.brain();
        if ctx.body.can_dig() && ctx.body.can_sniff() {
            brain.set_memory(&memory::SNIFFER_DIGGING, true);
        }
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::SNIFFER_SNIFFING_TARGET);
    }
}

/// Sniffs for a spot to dig, then sets off towards it (vanilla `SnifferAi.Sniffing`).
pub(super) struct Sniffing;

impl Sniffing {
    pub(super) fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (
                    memory::SNIFFER_SNIFFING_TARGET.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::SNIFF_COOLDOWN.key(), MemoryStatus::ValueAbsent),
            ],
            min_duration,
            max_duration,
            Self,
        )
    }
}

impl BehaviorHooks<SnifferEntity> for Sniffing {
    fn check_extra_start_conditions(&mut self, ctx: Ctx<'_, '_>) -> bool {
        !AgeableMob::is_baby(ctx.body) && ctx.body.can_sniff()
    }

    fn can_still_use(&mut self, ctx: Ctx<'_, '_>) -> bool {
        ctx.body.can_sniff()
    }

    fn start(&mut self, ctx: Ctx<'_, '_>) {
        ctx.body.transition_to(SnifferState::Sniffing);
    }

    /// Sniffing that ran its full time picks the spot to walk to.
    fn stop_with_timeout(&mut self, ctx: Ctx<'_, '_>, timed_out: bool) {
        ctx.body.transition_to(SnifferState::Idling);
        if !timed_out {
            return;
        }
        let Some(position) = ctx.body.calculate_dig_position() else {
            return;
        };
        let brain = ctx.brain();
        brain.set_memory(&memory::SNIFFER_SNIFFING_TARGET, position);
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_block(
                position,
                SPEED_MULTIPLIER_WHEN_SNIFFING,
                DIG_WALK_TARGET_CLOSE_ENOUGH_DIST,
            ),
        );
    }
}
