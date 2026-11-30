//! Vanilla `NeutralMob`: mobs that stay angry at whoever provoked them for a while, and
//! with the `universal_anger` game rule at every player.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::vanilla_game_rules::{FORGIVE_DEAD_PLAYERS, UNIVERSAL_ANGER};
use steel_utils::WorldAabb;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::{Difficulty, GameType};

use super::{Entity, EntityReference, LivingEntity, Mob, SharedEntity};
use crate::player::Player;
use crate::world::World;

/// Vanilla `NO_ANGER_END_TIME`: the anger end time of a mob that is not angry.
pub const NO_ANGER_END_TIME: i64 = -1;
const TAG_ANGER_END_TIME: &str = "anger_end_time";
const TAG_ANGRY_AT: &str = "angry_at";
/// Older saves stored the remaining anger ticks under this key instead of an end time.
const TAG_LEGACY_ANGER_TIME: &str = "AngerTime";
/// Vanilla `ServerPlayer.tellNeutralMobsThatIDied`: how far around a dead player's block
/// neutral mobs hear of the death, horizontally and vertically.
const PLAYER_DEATH_NOTIFY_HORIZONTAL: f64 = 32.0;
const PLAYER_DEATH_NOTIFY_VERTICAL: f64 = 10.0;

/// What a neutral mob is angry at and until when (vanilla `persistentAngerEndTime` and
/// `persistentAngerTarget`, which each vanilla `NeutralMob` stores itself).
#[derive(Debug, Clone)]
pub struct PersistentAnger {
    end_time: i64,
    target: Option<EntityReference>,
}

impl PersistentAnger {
    /// A mob that is not angry at anyone.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            end_time: NO_ANGER_END_TIME,
            target: None,
        }
    }
}

impl Default for PersistentAnger {
    fn default() -> Self {
        Self::new()
    }
}

/// Vanilla `NeutralMob`.
///
/// Implementors hold a [`PersistentAnger`] and choose how long they stay angry; everything
/// else is shared. Never call these while holding the anger lock: most of them re-enter it.
pub trait NeutralMob: Mob {
    /// The mob's anger state.
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger>;

    /// Vanilla `startPersistentAngerTimer`: stays angry for a mob-specific random time,
    /// usually through [`Self::set_time_to_remain_angry`].
    fn start_persistent_anger_timer(&self);

    /// Vanilla `getPersistentAngerEndTime`: the game time the anger ends at, or
    /// [`NO_ANGER_END_TIME`].
    fn persistent_anger_end_time(&self) -> i64 {
        self.persistent_anger().lock().end_time
    }

    /// Sets the game time the anger ends at.
    fn set_persistent_anger_end_time(&self, end_time: i64) {
        self.persistent_anger().lock().end_time = end_time;
    }

    /// Vanilla `setTimeToRemainAngry`: ends the anger `remaining_time` ticks from now.
    /// Without a world there is no clock, so nothing changes.
    fn set_time_to_remain_angry(&self, remaining_time: i64) {
        if let Some(world) = self.level() {
            self.set_persistent_anger_end_time(world.game_time() + remaining_time);
        }
    }

    /// Who the mob is angry at, if anyone in particular.
    fn persistent_anger_target(&self) -> Option<EntityReference> {
        self.persistent_anger().lock().target.clone()
    }

    /// Sets who the mob is angry at.
    fn set_persistent_anger_target(&self, target: Option<EntityReference>) {
        self.persistent_anger().lock().target = target;
    }

    /// Saves the anger end time and, if there is one, the anger target.
    fn add_persistent_anger_save_data(&self, nbt: &mut NbtCompound) {
        // Through the accessors: some mobs keep the end time in their synced data.
        nbt.insert(TAG_ANGER_END_TIME, self.persistent_anger_end_time());
        if let Some(target) = self.persistent_anger_target() {
            target.store(nbt, TAG_ANGRY_AT);
        }
    }

    /// Vanilla `readPersistentAngerSaveData`: the end time (or an older save's remaining
    /// time), then the target, which also becomes the mob's target once it is loaded.
    fn read_persistent_anger_save_data(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        if let Some(end_time) = nbt.long_value(TAG_ANGER_END_TIME) {
            self.set_persistent_anger_end_time(end_time);
        } else if let Some(anger_time) = nbt.int_value(TAG_LEGACY_ANGER_TIME) {
            self.set_time_to_remain_angry(i64::from(anger_time));
        } else {
            self.set_persistent_anger_end_time(NO_ANGER_END_TIME);
        }

        let Some(world) = self.level() else {
            return;
        };
        let target = EntityReference::read(&nbt, TAG_ANGRY_AT);
        let target_entity = target
            .as_ref()
            .and_then(|target| target.get_entity(&world))
            .filter(|entity| entity.is_living_entity());
        self.set_persistent_anger_target(target);
        let _ = self.set_target(target_entity.as_ref());
    }

    /// Vanilla `updatePersistentAnger`: takes the current target as the anger target,
    /// keeps the timer running while `stay_angry_if_target_present` and there is a target,
    /// and calms down once the timer runs out, the target dies, or it can no longer be
    /// fought.
    fn update_persistent_anger(&self, world: &World, stay_angry_if_target_present: bool) {
        let previous_target = self.target_unchecked();
        let persistent_anger_target = self.persistent_anger_target();
        let matches = |target: &SharedEntity| {
            persistent_anger_target
                .as_ref()
                .is_some_and(|reference| reference.uuid() == target.uuid())
        };
        if let Some(previous_target) = &previous_target
            && previous_target
                .as_living_entity()
                .is_some_and(LivingEntity::is_dead_or_dying)
            && matches(previous_target)
            && previous_target.as_mob().is_some()
        {
            self.stop_being_angry();
            return;
        }

        let target = self.target();
        if let Some(target) = &target {
            let new_target = !matches(target);
            if new_target {
                self.set_persistent_anger_target(Some(EntityReference::from_entity(target)));
            }
            if new_target || stay_angry_if_target_present {
                self.start_persistent_anger_timer();
            }
        }

        if persistent_anger_target.is_some()
            && !self.is_angry()
            && (target.as_ref().is_none_or(|target| {
                !target
                    .as_living_entity()
                    .is_some_and(is_valid_player_target)
            }) || !stay_angry_if_target_present)
        {
            self.stop_being_angry();
        }

        if persistent_anger_target
            .as_ref()
            .and_then(|reference| reference.get_entity(world))
            .is_some_and(|entity| {
                entity.as_player().is_some_and(|player| {
                    player.game_mode() == GameType::Creative
                        || player.is_spectator()
                        || world.difficulty() == Difficulty::Peaceful
                })
            })
        {
            self.stop_being_angry();
        }
    }

    /// Vanilla `isAngryAt`: whether this mob wants to fight `entity`, as its anger target
    /// or, with universal anger, as any player.
    fn is_angry_at(&self, entity: &dyn LivingEntity, world: &World) -> bool {
        if !Mob::can_attack(self, entity) {
            return false;
        }
        if is_valid_player_target(entity) && self.is_angry_at_all_players(world) {
            return true;
        }
        self.persistent_anger_target()
            .is_some_and(|reference| reference.uuid() == entity.uuid())
    }

    /// Vanilla `isAngryAtAllPlayers`: angry without a target while `universal_anger` holds.
    fn is_angry_at_all_players(&self, world: &World) -> bool {
        world.get_game_rule(&UNIVERSAL_ANGER)
            && self.is_angry()
            && self.persistent_anger_target().is_none()
    }

    /// Vanilla `isAngry`: the anger end time is still ahead.
    fn is_angry(&self) -> bool {
        let end_time = self.persistent_anger_end_time();
        end_time > 0
            && self
                .level()
                .is_some_and(|world| end_time - world.game_time() > 0)
    }

    /// Vanilla `playerDied`: forgives `player` when `forgive_dead_players` holds.
    fn player_died(&self, world: &World, player: &Player) {
        if world.get_game_rule(&FORGIVE_DEAD_PLAYERS)
            && self
                .persistent_anger_target()
                .is_some_and(|reference| reference.uuid() == player.uuid())
        {
            self.stop_being_angry();
        }
    }

    /// Calms down, then at once starts a new anger timer with no target, which under
    /// `universal_anger` means anger at every player.
    fn forget_current_target_and_refresh_universal_anger(&self) {
        self.stop_being_angry();
        self.start_persistent_anger_timer();
    }

    /// Forgets the anger, its target and whoever last hurt the mob.
    fn stop_being_angry(&self) {
        self.set_last_hurt_by_mob(None);
        self.set_persistent_anger_target(None);
        let _ = self.set_target(None);
        self.set_persistent_anger_end_time(NO_ANGER_END_TIME);
    }
}

/// Vanilla `NeutralMob.isValidPlayerTarget`: a player who can be fought.
fn is_valid_player_target(target: &dyn LivingEntity) -> bool {
    target.as_player().is_some_and(|player| {
        player.game_mode() != GameType::Creative
            && !player.is_spectator()
            && player
                .level()
                .is_some_and(|world| world.difficulty() != Difficulty::Peaceful)
    })
}

/// Vanilla `ServerPlayer.tellNeutralMobsThatIDied`: every neutral mob near `player`'s block
/// hears that it died.
pub(crate) fn tell_neutral_mobs_that_player_died(world: &World, player: &Player) {
    let search_box = WorldAabb::single(player.block_position().0).inflate_xyz(
        PLAYER_DEATH_NOTIFY_HORIZONTAL,
        PLAYER_DEATH_NOTIFY_VERTICAL,
        PLAYER_DEATH_NOTIFY_HORIZONTAL,
    );
    for entity in world.get_entities_in_aabb_matching(&search_box, |entity| {
        !entity.is_spectator() && entity.as_neutral_mob().is_some()
    }) {
        if let Some(neutral_mob) = entity.as_neutral_mob() {
            neutral_mob.player_died(world, player);
        }
    }
}
