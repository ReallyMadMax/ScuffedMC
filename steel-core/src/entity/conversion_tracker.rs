//! Vanilla `ConversionTracker`: a mob afflicted for long enough (a zombie under water, a
//! skeleton in powder snow) starts a conversion countdown, then turns into another type.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::entity_type::EntityTypeRef;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;

use crate::entity::{ConversionParams, LivingEntity, Mob};
use crate::world::World;

/// The conversion time saved while not converting.
const NOT_CONVERTING: i32 = -1;

/// What a [`ConversionTracker`] reads from and does to its mob.
pub(crate) trait ConversionSubject: Mob + Sized {
    /// The synced "converting" flag (vanilla `conversionId`).
    fn is_converting(&self) -> bool;
    fn set_converting(&self, converting: bool);
    /// Whether the affliction that leads to conversion is ongoing.
    fn is_afflicted(&self) -> bool;
    fn converts_to(&self) -> EntityTypeRef;
    /// The level event played at the converted mob.
    fn conversion_sound(&self) -> i32;
    /// Vanilla `postConversionStep`: adjusts the converted mob.
    fn after_conversion(&self, _converted: &dyn Mob, _world: &World) {}
}

#[derive(Debug, Default)]
struct ConversionTimers {
    affliction_time: i32,
    conversion_time: i32,
}

/// Vanilla `ConversionTracker`.
#[derive(Debug)]
pub(crate) struct ConversionTracker {
    timers: SyncMutex<ConversionTimers>,
    affliction_time_tag: &'static str,
    total_affliction_time: i32,
    conversion_time_tag: &'static str,
    total_conversion_time: i32,
}

impl ConversionTracker {
    #[must_use]
    pub(crate) fn new(
        affliction_time_tag: &'static str,
        total_affliction_time: i32,
        conversion_time_tag: &'static str,
        total_conversion_time: i32,
    ) -> Self {
        Self {
            timers: SyncMutex::new(ConversionTimers::default()),
            affliction_time_tag,
            total_affliction_time,
            conversion_time_tag,
            total_conversion_time,
        }
    }

    /// Counts the affliction up, or the running conversion down, converting once it
    /// runs out. Ending the affliction cancels both.
    pub(crate) fn tick<M: ConversionSubject>(&self, mob: &M) {
        let Some(world) = mob.level() else {
            return;
        };
        if !LivingEntity::is_alive(mob) || mob.is_no_ai() {
            return;
        }
        if !mob.is_afflicted() {
            self.timers.lock().affliction_time = -1;
            mob.set_converting(false);
            return;
        }
        if mob.is_converting() {
            let ran_out = {
                let mut timers = self.timers.lock();
                timers.conversion_time -= 1;
                timers.conversion_time < 0
            };
            if ran_out {
                Self::do_conversion(mob, &world);
            }
            return;
        }
        let afflicted_long_enough = {
            let mut timers = self.timers.lock();
            timers.affliction_time += 1;
            timers.affliction_time >= self.total_affliction_time
        };
        if afflicted_long_enough {
            self.start_conversion(mob, self.total_conversion_time);
        }
    }

    pub(crate) fn start_conversion<M: ConversionSubject>(&self, mob: &M, time: i32) {
        self.timers.lock().conversion_time = time;
        mob.set_converting(true);
    }

    #[cfg(test)]
    pub(crate) fn set_affliction_time(&self, affliction_time: i32) {
        self.timers.lock().affliction_time = affliction_time;
    }

    pub(crate) fn save<M: ConversionSubject>(&self, mob: &M, nbt: &mut NbtCompound) {
        let timers = self.timers.lock();
        let conversion_time = if mob.is_converting() {
            timers.conversion_time
        } else {
            NOT_CONVERTING
        };
        let affliction_time = if mob.is_afflicted() {
            timers.affliction_time
        } else {
            -1
        };
        nbt.insert(self.conversion_time_tag, conversion_time);
        nbt.insert(self.affliction_time_tag, affliction_time);
    }

    pub(crate) fn load<M: ConversionSubject>(&self, mob: &M, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.timers.lock().affliction_time = nbt.int_value(self.affliction_time_tag).unwrap_or(0);
        let conversion_time = nbt
            .int_value(self.conversion_time_tag)
            .unwrap_or(NOT_CONVERTING);
        if conversion_time == NOT_CONVERTING {
            mob.set_converting(false);
        } else {
            self.start_conversion(mob, conversion_time);
        }
    }

    fn do_conversion<M: ConversionSubject>(mob: &M, world: &World) {
        let finalize = |converted: &dyn Mob| {
            mob.after_conversion(converted, world);
            if !converted.is_silent() {
                world.level_event(mob.conversion_sound(), converted.block_position(), 0, None);
            }
        };
        let _ = mob.convert_to(
            mob.converts_to(),
            ConversionParams::single(true, true),
            Some(&finalize),
        );
    }
}
