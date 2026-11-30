//! Vanilla `WaterAnimal` and `AgeableWaterCreature`: mobs that breathe only in water.
//!
//! Vanilla keeps the two classes apart (`WaterAnimal extends PathfinderMob`,
//! `AgeableWaterCreature extends AgeableMob`) with identical air handling and surface spawn
//! rules, which both traits share here.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::{vanilla_blocks, vanilla_damage_types};
use steel_utils::BlockPos;

use crate::entity::damage::DamageSource;
use crate::entity::{AgeableMob, LivingEntity, PathfinderMob};
use crate::fluid::get_fluid_state_from_block;
use crate::world::LevelReader;

/// Air a water creature has while in water, in ticks.
const WATER_ANIMAL_AIR_SUPPLY: i32 = 300;
/// Damage per drowning hit out of water.
const DROWN_DAMAGE: f32 = 2.0;
/// Vanilla `WaterAnimal.AMBIENT_SOUND_INTERVAL`, in ticks.
pub(crate) const WATER_ANIMAL_AMBIENT_SOUND_INTERVAL: i32 = 120;
/// Vanilla `checkSurfaceWaterAnimalSpawnRules`: the lowest spawn height, this far below
/// sea level.
const SURFACE_SPAWN_DEPTH: i32 = 13;
/// Vanilla `WaterAnimal.getBaseExperienceReward`: `1 + nextInt(EXPERIENCE_ROLL_BOUND)`.
const EXPERIENCE_ROLL_BOUND: i32 = 3;

/// A mob that suffocates out of water (vanilla `WaterAnimal`).
pub trait WaterAnimal: PathfinderMob {
    /// Loses air out of water and drowns once it runs out; refills in water
    /// (vanilla `WaterAnimal.handleAirSupply`). `pre_tick_air_supply` is the air
    /// before the living base tick ran.
    fn handle_water_animal_air_supply(&self, pre_tick_air_supply: i32) {
        handle_out_of_water_air_supply(self, pre_tick_air_supply);
    }
}

/// An ageable mob that suffocates out of water (vanilla `AgeableWaterCreature`).
pub trait AgeableWaterCreature: AgeableMob + PathfinderMob {
    /// Vanilla `AgeableWaterCreature.handleAirSupply`, the same as
    /// [`WaterAnimal::handle_water_animal_air_supply`]. Dolphins breathe air and skip it.
    fn handle_ageable_water_creature_air_supply(&self, pre_tick_air_supply: i32) {
        handle_out_of_water_air_supply(self, pre_tick_air_supply);
    }
}

/// Vanilla `getBaseExperienceReward` of water creatures: one to three.
pub(crate) fn water_creature_experience_reward() -> i32 {
    1 + rand::random_range(0..EXPERIENCE_ROLL_BOUND)
}

/// Vanilla `checkSurfaceWaterAnimalSpawnRules` and
/// `checkSurfaceAgeableWaterCreatureSpawnRules`: water above and below a spawn at most
/// [`SURFACE_SPAWN_DEPTH`] below sea level.
pub(crate) fn check_surface_water_spawn(
    level: &(impl LevelReader + ?Sized),
    pos: BlockPos,
) -> bool {
    let sea_level = level.sea_level();
    pos.y() >= sea_level - SURFACE_SPAWN_DEPTH
        && pos.y() <= sea_level
        && get_fluid_state_from_block(level.get_block_state(pos.below())).is_water()
        && level.get_block_state(pos.above()).get_block() == &vanilla_blocks::WATER
}

fn handle_out_of_water_air_supply<M: PathfinderMob + ?Sized>(mob: &M, pre_tick_air_supply: i32) {
    if LivingEntity::is_alive(mob) && !mob.is_in_water() {
        mob.set_air_supply(pre_tick_air_supply - 1);
        if mob.should_take_drowning_damage() {
            mob.set_air_supply(0);
            if let Some(world) = mob.level() {
                mob.hurt(
                    &world,
                    &DamageSource::environment(&vanilla_damage_types::DROWN),
                    DROWN_DAMAGE,
                );
            }
        }
    } else {
        mob.set_air_supply(WATER_ANIMAL_AIR_SUPPLY);
    }
}
