//! Vanilla `ShoulderRidingEntity`: a tamable animal that can ride its owner's shoulder.

use std::sync::atomic::{AtomicI32, Ordering};

use super::{RemovalReason, TamableAnimal};
use crate::player::Player;
use crate::player::shoulder_entity_tag;

/// Vanilla `RIDE_COOLDOWN`: a rider waits this many ticks after spawning or jumping off
/// before it lands on a shoulder again.
const RIDE_COOLDOWN: i32 = 100;

/// Vanilla `rideCooldownCounter`.
#[derive(Debug, Default)]
pub struct ShoulderRidingBase {
    ride_cooldown_counter: AtomicI32,
}

impl ShoulderRidingBase {
    /// A rider fresh off a shoulder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ride_cooldown_counter: AtomicI32::new(0),
        }
    }
}

/// Vanilla `ShoulderRidingEntity`.
pub trait ShoulderRidingEntity: TamableAnimal {
    /// The rider's ride cooldown.
    fn shoulder_riding_base(&self) -> &ShoulderRidingBase;

    /// The start of vanilla `ShoulderRidingEntity.tick`: the ride cooldown runs.
    fn tick_ride_cooldown(&self) {
        self.shoulder_riding_base()
            .ride_cooldown_counter
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Vanilla `canSitOnShoulder`: the ride cooldown is over.
    fn can_sit_on_shoulder(&self) -> bool {
        self.shoulder_riding_base()
            .ride_cooldown_counter
            .load(Ordering::Relaxed)
            > RIDE_COOLDOWN
    }

    /// Vanilla `setEntityOnShoulder`: saves the rider onto a free shoulder of `player` and
    /// leaves the world; returns whether it did.
    fn set_entity_on_shoulder(&self, player: &Player) -> bool {
        if !player.set_entity_on_shoulder(shoulder_entity_tag(self.as_entity_event_source())) {
            return false;
        }
        self.set_removed(RemovalReason::Discarded);
        true
    }
}
