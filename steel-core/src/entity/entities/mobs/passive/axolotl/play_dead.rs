//! Vanilla `PlayDead` and `ValidatePlayDead`: the axolotl's act after being hurt.

use steel_registry::vanilla_mob_effects;

use super::AxolotlEntity;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorHooks, present, registered,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::{Entity as _, LivingEntity, MobEffectInstance};

/// Vanilla `Axolotl.TOTAL_PLAYDEAD_TIME`: the act lasts at most this long, in ticks, and
/// regenerates for as long.
pub(super) const TOTAL_PLAYDEAD_TIME: i32 = 200;
const REGENERATION_AMPLIFIER: i32 = 0;

/// Lies still and regenerates while the play-dead countdown runs (vanilla `PlayDead`).
pub(super) struct PlayDead;

impl PlayDead {
    pub(super) fn new() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::PLAY_DEAD_TICKS.key(), MemoryStatus::ValuePresent),
                (memory::HURT_BY_ENTITY.key(), MemoryStatus::ValuePresent),
            ],
            TOTAL_PLAYDEAD_TIME,
            Self,
        )
    }
}

impl BehaviorHooks<AxolotlEntity> for PlayDead {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, AxolotlEntity>) -> bool {
        ctx.body.is_in_water()
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, AxolotlEntity>) -> bool {
        ctx.body.is_in_water() && ctx.brain().has_memory_value(&memory::PLAY_DEAD_TICKS)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, AxolotlEntity>) {
        let brain = ctx.brain();
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::LOOK_TARGET);
        let _ = ctx.body.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::REGENERATION,
            TOTAL_PLAYDEAD_TIME,
            REGENERATION_AMPLIFIER,
        ));
    }
}

/// Counts the play-dead act down, ending it and forgetting the attacker at zero
/// (vanilla `ValidatePlayDead`).
pub(super) struct ValidatePlayDead;

impl ValidatePlayDead {
    pub(super) fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::PLAY_DEAD_TICKS),
                registered(&memory::HURT_BY_ENTITY),
            ),
            |ctx: &BehaviorContext<'_, E>, (play_dead_ticks, hurt_by)| {
                let brain = ctx.brain();
                let ticks = *play_dead_ticks.get();
                if ticks <= 0 {
                    play_dead_ticks.erase(brain);
                    hurt_by.erase(brain);
                    brain.use_default_activity();
                } else {
                    play_dead_ticks.set(brain, ticks - 1);
                }
                true
            },
        )
    }
}
