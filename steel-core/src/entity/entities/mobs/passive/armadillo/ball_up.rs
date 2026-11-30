//! Vanilla `ArmadilloAi.ArmadilloBallUp`: curled up, the armadillo peeks out while danger
//! lingers and unrolls once it is nearly forgotten.

use steel_registry::entity_data::ArmadilloState;
use steel_registry::sound_events;
use steel_utils::TICKS_PER_SECOND;
use steel_utils::entity_events::EntityStatus;

use super::ArmadilloEntity;
use crate::entity::Entity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::ai::brain::memory::{self, NEVER_EXPIRE};

/// Vanilla `TimeUtil.SECONDS_PER_MINUTE`.
const SECONDS_PER_MINUTE: i32 = 60;
/// Vanilla `BALL_UP_STAY_IN_STATE`: a ball-up lasts at most five minutes, in ticks.
const BALL_UP_STAY_IN_STATE: i32 = 5 * SECONDS_PER_MINUTE * TICKS_PER_SECOND;
/// Vanilla `DANGER_DETECTED_RECENTLY_DANGER_THRESHOLD`: while the danger memory lives
/// longer than this, in ticks, the danger counts as still around.
const DANGER_DETECTED_RECENTLY_DANGER_THRESHOLD: i64 = 75;
/// Vanilla `pickNextPeekTimer`: a peek comes this many ticks after the scared animation...
const MIN_PEEK_DELAY: i32 = 100;
/// ...up to this many.
const MAX_PEEK_DELAY: i32 = 400;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Rolls the armadillo up, keeps it curled while it stays threatened and unrolls it as
/// the danger fades.
pub(super) struct ArmadilloBallUp {
    next_peek_timer: i32,
    danger_was_around: bool,
}

impl ArmadilloBallUp {
    pub(super) const fn new() -> Behavior<Self> {
        Behavior::with_duration(
            Vec::new(),
            BALL_UP_STAY_IN_STATE,
            Self {
                next_peek_timer: 0,
                danger_was_around: false,
            },
        )
    }

    fn pick_next_peek_timer() -> i32 {
        ArmadilloState::Scared.animation_duration()
            + rand::random_range(MIN_PEEK_DELAY..=MAX_PEEK_DELAY)
    }
}

impl BehaviorHooks<ArmadilloEntity> for ArmadilloBallUp {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, ArmadilloEntity>) -> bool {
        ctx.body.on_ground() && !ctx.body.is_in_liquid()
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, ArmadilloEntity>) -> bool {
        ctx.body.state().is_threatened()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, ArmadilloEntity>) {
        ctx.body.roll_up();
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, ArmadilloEntity>) {
        if !ctx.body.can_stay_rolled_up() {
            ctx.body.roll_out();
        }
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, ArmadilloEntity>) {
        let body = ctx.body;
        if self.next_peek_timer > 0 {
            self.next_peek_timer -= 1;
        }

        if body.should_switch_to_scared_state() {
            body.switch_to_state(ArmadilloState::Scared);
            if body.on_ground() {
                body.play_sound(
                    &sound_events::ENTITY_ARMADILLO_LAND,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
            }
            return;
        }

        let state = body.state();
        // Vanilla reads a forgotten memory's lifetime as never expiring.
        let danger_tick_counter = ctx
            .brain()
            .time_until_expiry(&memory::DANGER_DETECTED_RECENTLY)
            .unwrap_or(NEVER_EXPIRE);
        let danger_is_around = danger_tick_counter > DANGER_DETECTED_RECENTLY_DANGER_THRESHOLD;
        if danger_is_around != self.danger_was_around {
            self.next_peek_timer = Self::pick_next_peek_timer();
        }
        self.danger_was_around = danger_is_around;

        let unrolling_duration = i64::from(ArmadilloState::Unrolling.animation_duration());
        if state == ArmadilloState::Scared {
            if self.next_peek_timer == 0 && body.on_ground() && danger_is_around {
                body.broadcast_entity_event(EntityStatus::ArmadilloPeek);
                self.next_peek_timer = Self::pick_next_peek_timer();
            }
            if danger_tick_counter < unrolling_duration {
                body.play_sound(
                    &sound_events::ENTITY_ARMADILLO_UNROLL_START,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
                body.switch_to_state(ArmadilloState::Unrolling);
            }
        } else if state == ArmadilloState::Unrolling && danger_tick_counter > unrolling_duration {
            body.switch_to_state(ArmadilloState::Scared);
        }
    }
}
