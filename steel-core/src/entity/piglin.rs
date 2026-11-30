//! Vanilla `AbstractPiglin`: what piglins and piglin brutes share.

use std::sync::atomic::{AtomicI32, Ordering};

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_entities, vanilla_mob_effects};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::Difficulty;

use crate::entity::{ConversionParams, Mob, MobEffectInstance, Monster};
use crate::world::World;

/// Vanilla `CONVERSION_TIME`: ticks outside the Nether before it zombifies.
pub const CONVERSION_TIME: i32 = 300;
/// Vanilla `finishConversion`: the zombified piglin is nauseous for ten seconds.
const CONVERSION_NAUSEA_TICKS: i32 = 200;
const IMMUNE_TO_ZOMBIFICATION_TAG: &str = "IsImmuneToZombification";
const TIME_IN_OVERWORLD_TAG: &str = "TimeInOverworld";
const CAN_PICK_UP_LOOT_TAG: &str = "CanPickUpLoot";
/// Vanilla `AbstractPiglin`'s pathfinding malus next to fire.
pub const FIRE_IN_NEIGHBOR_MALUS: f32 = 16.0;
/// Vanilla `AbstractPiglin`'s pathfinding malus in fire.
pub const FIRE_MALUS: f32 = -1.0;

/// Vanilla `AbstractPiglin`.
pub trait AbstractPiglin: Monster {
    /// Vanilla `timeInOverworld`.
    fn time_in_overworld(&self) -> &AtomicI32;

    /// Vanilla `canHunt`.
    fn can_hunt(&self) -> bool;

    /// Vanilla `isImmuneToZombification`.
    fn is_immune_to_zombification(&self) -> bool;

    /// Vanilla `setImmuneToZombification`.
    fn set_immune_to_zombification(&self, immune: bool);

    /// Vanilla `playConvertedSound`.
    fn play_converted_sound(&self);

    /// Vanilla `isAdult`.
    fn is_adult(&self) -> bool {
        !self.is_baby()
    }

    /// Vanilla `isConverting`: outside the Nether, unless immune or without AI.
    fn is_converting(&self) -> bool {
        !self.is_immune_to_zombification()
            && !self.is_no_ai()
            && self
                .level()
                .is_some_and(|world| world.piglins_zombify(self.position()))
    }

    /// Vanilla `AbstractPiglin.customServerAiStep`: counts down to zombifying.
    fn tick_piglin_conversion(&self, world: &World)
    where
        Self: Sized,
    {
        let time = self.time_in_overworld();
        if self.is_converting() {
            time.fetch_add(1, Ordering::Relaxed);
        } else {
            time.store(0, Ordering::Relaxed);
        }
        if time.load(Ordering::Relaxed) > CONVERSION_TIME {
            if world.difficulty() != Difficulty::Peaceful {
                self.play_converted_sound();
            }
            self.finish_conversion(world);
        }
    }

    /// Vanilla `finishConversion`: becomes a nauseous zombified piglin with its gear.
    fn finish_conversion(&self, _world: &World)
    where
        Self: Sized,
    {
        self.convert_to_zombified_piglin();
    }

    /// The conversion part of vanilla `AbstractPiglin.finishConversion`.
    fn convert_to_zombified_piglin(&self)
    where
        Self: Sized,
    {
        let finalize = |zombified: &dyn Mob| {
            let _ = zombified.add_mob_effect(MobEffectInstance::with_duration(
                vanilla_mob_effects::NAUSEA,
                CONVERSION_NAUSEA_TICKS,
                0,
            ));
        };
        let _ = self.convert_to(
            &vanilla_entities::ZOMBIFIED_PIGLIN,
            ConversionParams::single(true, true),
            Some(&finalize),
        );
    }

    /// Vanilla `AbstractPiglin.addAdditionalSaveData`.
    fn save_abstract_piglin(&self, nbt: &mut NbtCompound) {
        nbt.insert(
            IMMUNE_TO_ZOMBIFICATION_TAG,
            self.is_immune_to_zombification(),
        );
        nbt.insert(
            TIME_IN_OVERWORLD_TAG,
            self.time_in_overworld().load(Ordering::Relaxed),
        );
    }

    /// Vanilla `AbstractPiglin.readAdditionalSaveData`.
    fn load_abstract_piglin(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let flag =
            |name: &str, default: bool| nbt.byte_value(name).map_or(default, |value| value != 0);
        self.set_can_pick_up_loot(flag(CAN_PICK_UP_LOOT_TAG, true));
        self.set_immune_to_zombification(flag(IMMUNE_TO_ZOMBIFICATION_TAG, false));
        self.time_in_overworld().store(
            nbt.int_value(TIME_IN_OVERWORLD_TAG).unwrap_or(0),
            Ordering::Relaxed,
        );
    }
}
