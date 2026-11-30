//! Vanilla `WardenSpawnTracker`: a player's shrieker warning level.

use std::ptr;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::vanilla_entities;
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::{BlockPos, WorldAabb};

use crate::entity::Entity as _;
use crate::player::Player;
use crate::world::World;

const TICKS_SINCE_LAST_WARNING_KEY: &str = "ticks_since_last_warning";
const WARNING_LEVEL_KEY: &str = "warning_level";
const COOLDOWN_TICKS_KEY: &str = "cooldown_ticks";

/// A player's sculk shrieker warning level, shared with every player near the shrieker that
/// raises it.
///
/// The level fades by one every 12000 ticks without a warning and rises at most once per 200
/// ticks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WardenSpawnTracker {
    ticks_since_last_warning: i32,
    warning_level: i32,
    cooldown_ticks: i32,
}

impl WardenSpawnTracker {
    /// The warning level at which a shrieker summons a warden.
    pub const MAX_WARNING_LEVEL: i32 = 4;
    const MIN_WARNING_LEVEL: i32 = 0;
    /// Players within this many blocks of a shrieker share its warning.
    const PLAYER_SEARCH_RADIUS: f64 = 16.0;
    /// Side length of the box around a shrieker in which a warden prevents warnings.
    const WARNING_CHECK_DIAMETER: f64 = 48.0;
    const DECREASE_WARNING_LEVEL_EVERY_INTERVAL: i32 = 12000;
    const WARNING_LEVEL_INCREASE_COOLDOWN: i32 = 200;

    /// Creates a tracker with the given state, as loaded from vanilla data.
    #[must_use]
    pub const fn new(
        ticks_since_last_warning: i32,
        warning_level: i32,
        cooldown_ticks: i32,
    ) -> Self {
        Self {
            ticks_since_last_warning,
            warning_level,
            cooldown_ticks,
        }
    }

    /// Advances the tracker by one player tick, fading the warning level over time.
    pub fn tick(&mut self) {
        if self.ticks_since_last_warning >= Self::DECREASE_WARNING_LEVEL_EVERY_INTERVAL {
            self.decrease_warning_level();
            self.ticks_since_last_warning = 0;
        } else {
            self.ticks_since_last_warning += 1;
        }

        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
        }
    }

    /// Clears the warning level and cooldown.
    pub const fn reset(&mut self) {
        self.ticks_since_last_warning = 0;
        self.warning_level = 0;
        self.cooldown_ticks = 0;
    }

    /// Raises the shared warning level of `trigger_player` and the players near the shrieker
    /// at `pos`, returning the new level.
    ///
    /// Nothing changes, and `None` is returned, while a warden is nearby or any of those
    /// players is still on warning cooldown.
    #[must_use]
    pub fn try_warn(world: &World, pos: BlockPos, trigger_player: &Player) -> Option<i32> {
        if Self::has_nearby_warden(world, pos) {
            return None;
        }

        let nearby_players = Self::get_nearby_players(world, pos);
        let trigger_is_nearby = nearby_players
            .iter()
            .any(|player| ptr::eq(player.as_ref(), trigger_player));
        let players = nearby_players
            .iter()
            .map(AsRef::as_ref)
            .chain((!trigger_is_nearby).then_some(trigger_player))
            .collect::<Vec<&Player>>();

        if players
            .iter()
            .any(|player| player.warden_spawn_tracker().lock().on_cooldown())
        {
            return None;
        }

        // The first player with the highest warning level, as `Stream.max` picks on ties.
        let mut highest: Option<Self> = None;
        for player in &players {
            let tracker = *player.warden_spawn_tracker().lock();
            if highest.is_none_or(|highest| tracker.warning_level > highest.warning_level) {
                highest = Some(tracker);
            }
        }
        let mut spawn_tracker = highest?;
        spawn_tracker.increase_warning_level();
        for player in &players {
            player
                .warden_spawn_tracker()
                .lock()
                .copy_data(&spawn_tracker);
        }
        Some(spawn_tracker.warning_level)
    }

    const fn on_cooldown(&self) -> bool {
        self.cooldown_ticks > 0
    }

    fn has_nearby_warden(world: &World, pos: BlockPos) -> bool {
        let area_to_check = WorldAabb::of_size(
            pos.get_center(),
            Self::WARNING_CHECK_DIAMETER,
            Self::WARNING_CHECK_DIAMETER,
            Self::WARNING_CHECK_DIAMETER,
        );
        !world
            .get_entities_of_class_matching(&area_to_check, |entity| {
                entity.entity_type() == &vanilla_entities::WARDEN
            })
            .is_empty()
    }

    fn get_nearby_players(world: &World, pos: BlockPos) -> Vec<Arc<Player>> {
        let origin: DVec3 = pos.get_center();
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            if !player.is_spectator()
                && player.position().distance_squared(origin)
                    < Self::PLAYER_SEARCH_RADIUS * Self::PLAYER_SEARCH_RADIUS
                && player.is_alive()
            {
                players.push(Arc::clone(player));
            }
            true
        });
        players
    }

    fn increase_warning_level(&mut self) {
        if !self.on_cooldown() {
            self.ticks_since_last_warning = 0;
            self.cooldown_ticks = Self::WARNING_LEVEL_INCREASE_COOLDOWN;
            self.set_warning_level(self.warning_level + 1);
        }
    }

    fn decrease_warning_level(&mut self) {
        self.set_warning_level(self.warning_level - 1);
    }

    /// Sets the warning level, clamped to the valid levels.
    pub fn set_warning_level(&mut self, warning_level: i32) {
        self.warning_level = warning_level.clamp(Self::MIN_WARNING_LEVEL, Self::MAX_WARNING_LEVEL);
    }

    /// The current warning level.
    #[must_use]
    pub const fn get_warning_level(&self) -> i32 {
        self.warning_level
    }

    /// Ticks left until the warning level can rise again.
    #[must_use]
    pub const fn cooldown_ticks(&self) -> i32 {
        self.cooldown_ticks
    }

    /// Ticks since the warning level last rose or faded.
    #[must_use]
    pub const fn ticks_since_last_warning(&self) -> i32 {
        self.ticks_since_last_warning
    }

    const fn copy_data(&mut self, copy_from: &Self) {
        self.warning_level = copy_from.warning_level;
        self.cooldown_ticks = copy_from.cooldown_ticks;
        self.ticks_since_last_warning = copy_from.ticks_since_last_warning;
    }

    /// Vanilla `WardenSpawnTracker.CODEC` decoding; `None` when a field is negative or not a
    /// number.
    #[must_use]
    pub fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let read = |key: &str| match nbt.get(key) {
            Some(tag) => tag.codec_i32().filter(|value| *value >= 0),
            None => Some(0),
        };
        Some(Self::new(
            read(TICKS_SINCE_LAST_WARNING_KEY)?,
            read(WARNING_LEVEL_KEY)?,
            read(COOLDOWN_TICKS_KEY)?,
        ))
    }

    /// Vanilla `WardenSpawnTracker.CODEC` encoding.
    #[must_use]
    pub fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(TICKS_SINCE_LAST_WARNING_KEY, self.ticks_since_last_warning);
        nbt.insert(WARNING_LEVEL_KEY, self.warning_level);
        nbt.insert(COOLDOWN_TICKS_KEY, self.cooldown_ticks);
        nbt
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use glam::DVec3;
    use simdnbt::borrow::{NbtCompound as NbtCompoundView, read_compound};
    use simdnbt::owned::NbtCompound;
    use steel_utils::{BlockPos, ChunkPos};

    use super::WardenSpawnTracker;
    use crate::bootstrap::init_globals;
    use crate::entity::{Entity as _, next_entity_id};
    use crate::player::{Player, ResetReason};
    use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const SHRIEKER_POS: BlockPos = BlockPos::new(8, 64, 8);

    fn player_at(world: &Arc<World>, name: &str, pos: DVec3) -> Arc<Player> {
        let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
        assert!(player.try_set_position(pos).is_ok());
        assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        player
    }

    fn load(nbt: &NbtCompound) -> Option<WardenSpawnTracker> {
        let mut bytes = Vec::new();
        nbt.write(&mut bytes);
        let Ok(borrowed) = read_compound(&mut Cursor::new(bytes.as_slice())) else {
            panic!("written NBT should parse");
        };
        let view: NbtCompoundView<'_, '_> = (&borrowed).into();
        WardenSpawnTracker::load(&view)
    }

    #[test]
    fn a_warning_raises_every_nearby_player_past_the_highest_level() {
        init_globals();
        let fixture = fresh_test_world("warden_spawn_tracker_share");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(SHRIEKER_POS));
        let trigger = player_at(world, "Trigger", DVec3::new(8.5, 64.0, 10.5));
        let warned_before = player_at(world, "Warned", DVec3::new(10.5, 64.0, 8.5));
        let far_away = player_at(world, "FarAway", DVec3::new(8.5, 64.0, 30.5));
        warned_before
            .warden_spawn_tracker()
            .lock()
            .set_warning_level(2);

        assert_eq!(
            WardenSpawnTracker::try_warn(world, SHRIEKER_POS, &trigger),
            Some(3)
        );
        for player in [&trigger, &warned_before] {
            assert_eq!(player.warden_spawn_tracker().lock().get_warning_level(), 3);
        }
        assert_eq!(
            far_away.warden_spawn_tracker().lock().get_warning_level(),
            0
        );

        // Every warned player is now on cooldown, so the next warning is refused.
        assert_eq!(
            WardenSpawnTracker::try_warn(world, SHRIEKER_POS, &trigger),
            None
        );
    }

    #[test]
    fn the_warning_level_fades_once_twelve_thousand_ticks_pass_without_warning() {
        let mut tracker = WardenSpawnTracker::new(0, 2, 0);
        for _ in 0..WardenSpawnTracker::DECREASE_WARNING_LEVEL_EVERY_INTERVAL {
            tracker.tick();
        }
        assert_eq!(tracker.get_warning_level(), 2);
        tracker.tick();
        assert_eq!(tracker.get_warning_level(), 1);
        assert_eq!(tracker.ticks_since_last_warning(), 0);
    }

    #[test]
    fn tracker_nbt_defaults_missing_fields_and_rejects_negative_ones() {
        init_globals();
        let tracker = WardenSpawnTracker::new(40, 3, 160);
        assert_eq!(load(&tracker.save()), Some(tracker));

        let mut only_level = NbtCompound::new();
        only_level.insert("warning_level", 2);
        assert_eq!(load(&only_level), Some(WardenSpawnTracker::new(0, 2, 0)));

        let mut negative = tracker.save();
        while negative.remove("cooldown_ticks").is_some() {}
        negative.insert("cooldown_ticks", -1);
        assert_eq!(load(&negative), None);
    }
}
