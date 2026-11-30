//! Vanilla `BreakDoorGoal`: a mob blocked by a closed wooden door on its path hits it
//! until it breaks, on the difficulties the goal allows.

use steel_registry::level_events;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_utils::types::{Difficulty, InteractionHand};

use super::door_interact::DoorInteractGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `DEFAULT_DOOR_BREAK_TIME`, the minimum ticks a door takes to break.
const DEFAULT_DOOR_BREAK_TIME: i32 = 240;
/// The breaker gives up once farther than this from the door's center.
const MAX_DOOR_DISTANCE: f64 = 2.0;
/// One tick in this many plays the hit sound and swings.
const HIT_SOUND_CHANCE: i32 = 20;
/// The crack overlay has this many stages.
const BREAK_PROGRESS_STAGES: f32 = 10.0;
/// Clears the crack overlay.
const NO_BREAK_PROGRESS: i32 = -1;

pub(crate) struct BreakDoorGoal {
    door: DoorInteractGoal,
    valid_difficulties: fn(Difficulty) -> bool,
    break_time: i32,
    last_break_progress: i32,
    door_break_time: i32,
}

impl BreakDoorGoal {
    #[must_use]
    pub(crate) const fn new(valid_difficulties: fn(Difficulty) -> bool) -> Self {
        Self {
            door: DoorInteractGoal::new(),
            valid_difficulties,
            break_time: 0,
            last_break_progress: NO_BREAK_PROGRESS,
            door_break_time: -1,
        }
    }

    fn get_door_break_time(&self) -> i32 {
        DEFAULT_DOOR_BREAK_TIME.max(self.door_break_time)
    }

    fn is_valid_difficulty(&self, mob: &dyn PathfinderMob) -> bool {
        mob.level()
            .is_some_and(|world| (self.valid_difficulties)(world.difficulty()))
    }
}

impl Goal for BreakDoorGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !self.door.can_use(mob) {
            return false;
        }
        let Some(world) = mob.level() else {
            return false;
        };
        world.get_game_rule(&MOB_GRIEFING)
            && self.is_valid_difficulty(mob)
            && !self.door.is_open(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.door.start(mob);
        self.break_time = 0;
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.break_time <= self.get_door_break_time()
            && !self.door.is_open(mob)
            && self
                .door
                .door_pos()
                .closer_to_center_than(mob.position(), MAX_DOOR_DISTANCE)
            && self.is_valid_difficulty(mob)
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(world) = mob.level() {
            world.broadcast_block_destruction(mob.id(), self.door.door_pos(), NO_BREAK_PROGRESS);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.door.tick(mob);
        let Some(world) = mob.level() else {
            return;
        };
        let door_pos = self.door.door_pos();
        if rand::random_range(0..HIT_SOUND_CHANCE) == 0 {
            world.level_event(level_events::SOUND_ZOMBIE_WOODEN_DOOR, door_pos, 0, None);
            if !mob.living_base().swing_state().swinging() {
                let hand = mob
                    .living_base()
                    .active_item_use()
                    .map_or(InteractionHand::MainHand, |active| active.hand());
                mob.swing_for_attack(hand);
            }
        }

        self.break_time += 1;
        let progress = (self.break_time as f32 / self.get_door_break_time() as f32
            * BREAK_PROGRESS_STAGES) as i32;
        if progress != self.last_break_progress {
            world.broadcast_block_destruction(mob.id(), door_pos, progress);
            self.last_break_progress = progress;
        }

        if self.break_time == self.get_door_break_time() && self.is_valid_difficulty(mob) {
            world.remove_block(door_pos, false);
            world.level_event(level_events::SOUND_ZOMBIE_DOOR_CRASH, door_pos, 0, None);
            // Vanilla reads the state after removing the door.
            let state = world.get_block_state(door_pos);
            world.destroy_block_effect(door_pos, u32::from(state.0), None);
        }
    }
}
