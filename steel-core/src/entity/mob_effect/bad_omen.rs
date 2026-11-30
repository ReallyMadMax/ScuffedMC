//! `BadOmenMobEffect` behavior.

use steel_registry::vanilla_mob_effects;
use steel_utils::types::Difficulty;

use super::MobEffectBehavior;
use crate::entity::{Entity as _, LivingEntity, MobEffectInstance};
use crate::world::World;

/// Vanilla `MobEffectInstance(RAID_OMEN, 600, amplification)`: thirty seconds of omen.
const RAID_OMEN_DURATION: i32 = 600;

/// Bad omen mob effect behavior.
pub struct BadOmenBehavior;

impl MobEffectBehavior for BadOmenBehavior {
    fn should_apply_effect_tick_this_tick(&self, _tick_count: i32, _amplifier: i32) -> bool {
        true
    }

    /// Vanilla `applyEffectTick`: a player walking into a village whose raid can still
    /// grow trades the bad omen for a raid omen there.
    fn apply_effect_tick(&self, world: &World, user: &dyn LivingEntity, amplifier: i32) -> bool {
        let Some(player) = user.as_player() else {
            return true;
        };
        if player.is_spectator() || world.difficulty() == Difficulty::Peaceful {
            return true;
        }
        let pos = player.block_position();
        if !world.is_village(pos) {
            return true;
        }
        let raid_can_grow = world
            .raids
            .raid_at(pos)
            .is_none_or(|raid| raid.raid_omen_level() < raid.max_raid_omen_level());
        if !raid_can_grow {
            return true;
        }
        let _ = player.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::RAID_OMEN,
            RAID_OMEN_DURATION,
            amplifier,
        ));
        player.set_raid_omen_position(Some(pos));
        false
    }
}
