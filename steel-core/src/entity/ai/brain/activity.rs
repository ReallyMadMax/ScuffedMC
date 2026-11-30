//! Vanilla `Activity` and `ActivityData`.

use super::behavior::BehaviorControl;
use super::memory::{MemoryKey, MemoryStatus};

/// A named set of behaviors a brain runs together (vanilla `Activity`).
///
/// Vanilla compares activities by name, so equality and hashing use the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Activity {
    name: &'static str,
}

impl Activity {
    /// Runs alongside every other activity.
    pub const CORE: Self = Self::new("core");
    /// The default activity.
    pub const IDLE: Self = Self::new("idle");
    /// Fighting an attack target.
    pub const FIGHT: Self = Self::new("fight");
    /// Jumping far towards a chosen landing spot.
    pub const LONG_JUMP: Self = Self::new("long_jump");
    /// Catching an attack target with the tongue.
    pub const TONGUE: Self = Self::new("tongue");
    /// Moving through water.
    pub const SWIM: Self = Self::new("swim");
    /// Looking for a place to lay spawn.
    pub const LAY_SPAWN: Self = Self::new("lay_spawn");
    /// Walking to a scented spot to dig there.
    pub const SNIFF: Self = Self::new("sniff");
    /// Digging up a scented spot.
    pub const DIG: Self = Self::new("dig");
    /// Fleeing after being hurt.
    pub const PANIC: Self = Self::new("panic");
    /// Lying still after being hurt, to be left alone.
    pub const PLAY_DEAD: Self = Self::new("play_dead");
    /// Lining up and charging at a target.
    pub const RAM: Self = Self::new("ram");
    /// Working at a job site.
    pub const WORK: Self = Self::new("work");
    /// Gathering at a meeting point.
    pub const MEET: Self = Self::new("meet");
    /// Sleeping at home.
    pub const REST: Self = Self::new("rest");
    /// A child's playtime.
    pub const PLAY: Self = Self::new("play");
    /// Hiding indoors from a raid or danger.
    pub const HIDE: Self = Self::new("hide");
    /// Gathering before a raid.
    pub const PRE_RAID: Self = Self::new("pre_raid");
    /// Sheltering during a raid.
    pub const RAID: Self = Self::new("raid");
    /// Rising out of the ground (warden).
    pub const EMERGE: Self = Self::new("emerge");
    /// Roaring at a target before the fight (warden).
    pub const ROAR: Self = Self::new("roar");
    /// Walking to a disturbance (warden).
    pub const INVESTIGATE: Self = Self::new("investigate");
    /// Fleeing a remembered threat.
    pub const AVOID: Self = Self::new("avoid");
    /// Admiring a gold item (piglin).
    pub const ADMIRE_ITEM: Self = Self::new("admire_item");
    /// Celebrating a kill (piglin).
    pub const CELEBRATE: Self = Self::new("celebrate");
    /// Riding another mob (piglin).
    pub const RIDE: Self = Self::new("ride");

    /// An activity registered under `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self { name }
    }

    /// The vanilla activity a scheduled `minecraft:` activity id names, or `None` for
    /// an unknown one.
    #[must_use]
    pub fn from_id(id: &'static str) -> Option<Self> {
        let name = id.strip_prefix("minecraft:")?;
        [
            Self::CORE,
            Self::IDLE,
            Self::WORK,
            Self::PLAY,
            Self::REST,
            Self::MEET,
            Self::PANIC,
            Self::RAID,
            Self::PRE_RAID,
            Self::HIDE,
            Self::FIGHT,
        ]
        .into_iter()
        .find(|activity| activity.name == name)
        .or(Some(Self::new(name)))
    }

    /// The registered name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Vanilla `Activity.hashCode`: Java's `String.hashCode` of the name.
    pub(super) fn java_hash_code(self) -> i32 {
        self.name.encode_utf16().fold(0_i32, |hash, unit| {
            hash.wrapping_mul(31).wrapping_add(i32::from(unit))
        })
    }
}

/// One activity's prioritized behaviors and entry requirements (vanilla `ActivityData`).
pub struct ActivityData<E: ?Sized> {
    pub(super) activity: Activity,
    pub(super) behaviors: Vec<(i32, Box<dyn BehaviorControl<E>>)>,
    pub(super) conditions: Vec<(MemoryKey, MemoryStatus)>,
    pub(super) memories_to_erase_when_stopped: Vec<MemoryKey>,
}

impl<E: ?Sized> ActivityData<E> {
    /// Behaviors prioritized in list order, starting at `priority_of_first_behavior`.
    #[must_use]
    pub fn create(
        activity: Activity,
        priority_of_first_behavior: i32,
        behaviors: Vec<Box<dyn BehaviorControl<E>>>,
    ) -> Self {
        Self::with_conditions(activity, priority_of_first_behavior, behaviors, Vec::new())
    }

    /// Like [`Self::create`], only entered while `conditions` hold.
    #[must_use]
    pub fn with_conditions(
        activity: Activity,
        priority_of_first_behavior: i32,
        behaviors: Vec<Box<dyn BehaviorControl<E>>>,
        conditions: Vec<(MemoryKey, MemoryStatus)>,
    ) -> Self {
        Self::from_priority_pairs(
            activity,
            Self::create_priority_pairs(priority_of_first_behavior, behaviors),
            conditions,
            Vec::new(),
        )
    }

    /// Like [`Self::create`], only entered while `memory` holds a value, which is
    /// erased once the activity stops.
    #[must_use]
    pub fn with_erased_memory(
        activity: Activity,
        priority_of_first_behavior: i32,
        behaviors: Vec<Box<dyn BehaviorControl<E>>>,
        memory: MemoryKey,
    ) -> Self {
        Self::from_priority_pairs(
            activity,
            Self::create_priority_pairs(priority_of_first_behavior, behaviors),
            vec![(memory, MemoryStatus::ValuePresent)],
            vec![memory],
        )
    }

    /// Behaviors with explicit priorities.
    #[must_use]
    pub fn from_priority_pairs(
        activity: Activity,
        behaviors: Vec<(i32, Box<dyn BehaviorControl<E>>)>,
        conditions: Vec<(MemoryKey, MemoryStatus)>,
        memories_to_erase_when_stopped: Vec<MemoryKey>,
    ) -> Self {
        Self {
            activity,
            behaviors,
            conditions,
            memories_to_erase_when_stopped,
        }
    }

    /// Pairs `behaviors` with consecutive priorities starting at `priority_of_first_behavior`.
    #[must_use]
    pub fn create_priority_pairs(
        priority_of_first_behavior: i32,
        behaviors: Vec<Box<dyn BehaviorControl<E>>>,
    ) -> Vec<(i32, Box<dyn BehaviorControl<E>>)> {
        (priority_of_first_behavior..).zip(behaviors).collect()
    }
}
