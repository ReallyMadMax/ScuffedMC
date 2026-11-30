//! Vanilla `Raid`: one village's raid, from the first horn to victory or defeat.
//!
//! The raid's state sits behind short-lived locks, never held while entity code runs,
//! since raiders call back into their raid. Raiders are kept weakly: vanilla holds them
//! strongly and drops removed ones every second, which a dropped weak handle matches.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Weak};

use glam::DVec3;
use serde::{Deserialize, Serialize};
use steel_protocol::packets::game::{BossBarColor, BossBarOverlay, CSound, SoundSource};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{
    sound_events, vanilla_blocks, vanilla_custom_stats, vanilla_entities, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, SectionPos, translations};
use text_components::{Modifier as _, TextComponent};
use uuid::Uuid;

use super::Raider;
use crate::chunk::heightmap::HeightmapType;
use crate::entity::SpawnPlacements;
use crate::entity::create_entity_instance;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, MobEffectInstance, SharedEntity,
    start_riding_entities_with_force,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::boss_event::ServerBossEvent;
use crate::world::{LevelReader as _, World};

/// Vanilla `ALLOW_SPAWNING_WITHIN_VILLAGE_SECONDS_THRESHOLD`.
const ALLOW_SPAWNING_WITHIN_VILLAGE_SECONDS: i32 = 7;
/// Vanilla `SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER`.
const NEW_CENTER_SECTION_RADIUS: i32 = 2;
/// Vanilla `VILLAGE_SEARCH_RADIUS`: how far out, in blocks per unit of `howFar`, waves spawn.
const VILLAGE_SEARCH_RADIUS: f32 = 32.0;
/// Vanilla `RAID_TIMEOUT_TICKS`.
const RAID_TIMEOUT_TICKS: i64 = 48_000;
/// Vanilla `NUM_SPAWN_ATTEMPTS`.
const NUM_SPAWN_ATTEMPTS: i32 = 5;
/// Vanilla `POST_RAID_TICK_LIMIT`.
const POST_RAID_TICK_LIMIT: i32 = 40;
/// Vanilla `DEFAULT_PRE_RAID_TICKS`: the wait before each wave.
const PRE_RAID_TICKS: i32 = 300;
/// Vanilla `MAX_NO_ACTION_TIME`: an idle raider beyond this may leave its raid.
pub(crate) const MAX_NO_ACTION_TIME: i32 = 2400;
/// Vanilla `MAX_CELEBRATION_TICKS`.
const MAX_CELEBRATION_TICKS: i32 = 600;
/// Vanilla `OUTSIDE_RAID_BOUNDS_TIMEOUT`, counted in seconds.
const OUTSIDE_RAID_BOUNDS_TIMEOUT: i32 = 30;
/// Vanilla `DEFAULT_MAX_RAID_OMEN_LEVEL`.
const MAX_RAID_OMEN_LEVEL: i32 = 5;
/// Vanilla `LOW_MOB_THRESHOLD`: from this few raiders, the bar counts them.
const LOW_MOB_THRESHOLD: usize = 2;
/// Vanilla `HERO_OF_THE_VILLAGE_DURATION`.
const HERO_OF_THE_VILLAGE_DURATION: i32 = 48_000;
/// Vanilla `VALID_RAID_RADIUS_SQR`: a raid covers 96 blocks around its center.
pub(crate) const VALID_RAID_RADIUS_SQR: i32 = 9216;
/// Vanilla `RAID_REMOVAL_THRESHOLD_SQR`: raiders beyond 112 blocks leave the raid.
const RAID_REMOVAL_THRESHOLD_SQR: f64 = 12_544.0;
/// Vanilla `VALID_RAID_RADIUS`: spawn spots this far above or below the center are skipped.
const VALID_RAID_RADIUS: i32 = 96;
/// Vanilla `tickCount > 600`: young raiders skip the idle and lookup checks.
const SETTLED_RAIDER_TICKS: i32 = 600;
/// Vanilla's once-a-second checks.
const SECOND: i32 = 20;
/// Vanilla `findRandomSpawnPos`: `0.22F * secondsRemaining - 0.24F`.
const HOW_FAR_PER_SECOND: f32 = 0.22;
const HOW_FAR_OFFSET: f32 = 0.24;
/// Vanilla `findRandomSpawnPos(level, 20)` and the cached search `(level, 8)`.
const WAVE_SPAWN_TRIES: i32 = 20;
const CACHED_SPAWN_TRIES: i32 = 8;
/// Vanilla `random.nextInt(3) * Mth.floor(howFar)` jitter.
const SPAWN_JITTER: i32 = 3;
/// Vanilla `hasChunksAt(x - 10, z - 10, x + 10, z + 10)`.
const SPAWN_AREA_RADIUS: i32 = 10;
/// Vanilla `playSound`: the horn plays 13 blocks from each player toward the raid.
const HORN_DISTANCE: f64 = 13.0;
const HORN_RANGE: f64 = 64.0;
const HORN_VOLUME: f32 = 64.0;
const HORN_PITCH: f32 = 1.0;
/// Vanilla `getEnchantOdds` by raid omen level 2 to 5.
const ENCHANT_ODDS: [f32; 4] = [0.1, 0.25, 0.5, 0.75];

/// Vanilla `Raid.RaidStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RaidStatus {
    /// Waves are still coming.
    Ongoing,
    /// Every wave fell.
    Victory,
    /// The village fell.
    Loss,
    /// The raid ended without a winner and is dropped.
    Stopped,
}

/// Vanilla `Raid.RaiderType`: who spawns in which wave before bonuses.
struct RaiderType {
    entity_type: EntityTypeRef,
    spawns_per_wave_before_bonus: [i32; 8],
}

/// Vanilla `RaiderType.VALUES`.
fn raider_types() -> [RaiderType; 5] {
    [
        RaiderType {
            entity_type: &vanilla_entities::VINDICATOR,
            spawns_per_wave_before_bonus: [0, 0, 2, 0, 1, 4, 2, 5],
        },
        RaiderType {
            entity_type: &vanilla_entities::EVOKER,
            spawns_per_wave_before_bonus: [0, 0, 0, 0, 0, 1, 1, 2],
        },
        RaiderType {
            entity_type: &vanilla_entities::PILLAGER,
            spawns_per_wave_before_bonus: [0, 4, 3, 3, 4, 4, 4, 2],
        },
        RaiderType {
            entity_type: &vanilla_entities::WITCH,
            spawns_per_wave_before_bonus: [0, 0, 0, 0, 3, 0, 0, 1],
        },
        RaiderType {
            entity_type: &vanilla_entities::RAVAGER,
            spawns_per_wave_before_bonus: [0, 0, 0, 1, 0, 1, 0, 2],
        },
    ]
}

/// Vanilla `getNumGroups`: waves per raid by difficulty.
#[must_use]
pub const fn num_groups(difficulty: Difficulty) -> i32 {
    match difficulty {
        Difficulty::Peaceful => 0,
        Difficulty::Easy => 3,
        Difficulty::Normal => 5,
        Difficulty::Hard => 7,
    }
}

/// Vanilla `Vec3i.distSqr`.
fn dist_sqr(a: BlockPos, b: BlockPos) -> f64 {
    let dx = f64::from(a.x() - b.x());
    let dy = f64::from(a.y() - b.y());
    let dz = f64::from(a.z() - b.z());
    dx * dx + dy * dy + dz * dz
}

/// Vanilla `Mth.createInsecureUUID`: a version 4 UUID from `random`.
fn insecure_uuid(random: &mut RandomSource) -> Uuid {
    const VERSION_CLEAR: i64 = -61_441;
    const VERSION_FOUR: i64 = 16_384;
    const VARIANT_CLEAR: i64 = 4_611_686_018_427_387_903;
    let most = random.next_i64() & VERSION_CLEAR | VERSION_FOUR;
    let least = random.next_i64() & VARIANT_CLEAR | i64::MIN;
    Uuid::from_u64_pair(most as u64, least as u64)
}

/// A raider in a wave, remembered weakly.
#[derive(Clone)]
struct WaveMember {
    id: i32,
    uuid: Uuid,
    entity: Weak<dyn Entity>,
}

impl WaveMember {
    fn of(entity: &SharedEntity) -> Self {
        Self {
            id: entity.id(),
            uuid: entity.uuid(),
            entity: Arc::downgrade(entity),
        }
    }
}

struct RaidState {
    /// Vanilla `groupToLeaderMap`.
    leaders: BTreeMap<i32, WaveMember>,
    /// Vanilla `groupRaiderMap`.
    waves: BTreeMap<i32, Vec<WaveMember>>,
    heroes_of_the_village: BTreeSet<Uuid>,
    ticks_active: i64,
    center: BlockPos,
    started: bool,
    total_health: f32,
    raid_omen_level: i32,
    active: bool,
    groups_spawned: i32,
    post_raid_ticks: i32,
    raid_cooldown_ticks: i32,
    random: RandomSource,
    num_groups: i32,
    status: RaidStatus,
    celebration_ticks: i32,
    wave_spawn_pos: Option<BlockPos>,
}

impl RaidState {
    fn total_raiders_alive(&self) -> usize {
        self.waves.values().map(Vec::len).sum()
    }

    const fn is_over(&self) -> bool {
        matches!(self.status, RaidStatus::Victory | RaidStatus::Loss)
    }

    const fn has_bonus_wave(&self) -> bool {
        self.raid_omen_level > 1
    }

    const fn has_spawned_bonus_wave(&self) -> bool {
        self.groups_spawned > self.num_groups
    }

    const fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.num_groups
    }

    const fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() {
            !self.has_spawned_bonus_wave()
        } else {
            !self.is_final_wave()
        }
    }

    fn should_spawn_bonus_group(&self) -> bool {
        self.is_final_wave() && self.total_raiders_alive() == 0 && self.has_bonus_wave()
    }

    fn should_spawn_group(&self) -> bool {
        self.raid_cooldown_ticks == 0
            && (self.groups_spawned < self.num_groups || self.should_spawn_bonus_group())
            && self.total_raiders_alive() == 0
    }

    fn all_members(&self) -> Vec<WaveMember> {
        self.waves.values().flatten().cloned().collect()
    }
}

/// The saved form of a raid (vanilla `Raid.MAP_CODEC`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedRaid {
    pub(crate) started: bool,
    pub(crate) active: bool,
    pub(crate) ticks_active: i64,
    pub(crate) raid_omen_level: i32,
    pub(crate) groups_spawned: i32,
    pub(crate) cooldown_ticks: i32,
    pub(crate) post_raid_ticks: i32,
    pub(crate) total_health: f32,
    pub(crate) group_count: i32,
    pub(crate) status: RaidStatus,
    pub(crate) center: [i32; 3],
    pub(crate) heroes_of_the_village: Vec<Uuid>,
}

/// Vanilla `Raid`.
pub struct Raid {
    state: SyncMutex<RaidState>,
    boss_event: SyncMutex<ServerBossEvent>,
}

fn raid_name() -> TextComponent {
    TextComponent::translated(translations::EVENT_MINECRAFT_RAID.msg())
}

fn runtime_random() -> RandomSource {
    RandomSource::Legacy(LegacyRandom::from_seed(rand::random()))
}

impl Raid {
    fn with_state(state: RaidState, mut random: RandomSource) -> Self {
        let boss_event = ServerBossEvent::new(
            insecure_uuid(&mut random),
            raid_name(),
            BossBarColor::Red,
            BossBarOverlay::Notched10,
        );
        Self {
            state: SyncMutex::new(RaidState { random, ..state }),
            boss_event: SyncMutex::new(boss_event),
        }
    }

    /// Vanilla `new Raid(center, difficulty)`: an active raid waiting for its first wave.
    #[must_use]
    pub fn new(center: BlockPos, difficulty: Difficulty) -> Self {
        let raid = Self::with_state(
            RaidState {
                leaders: BTreeMap::new(),
                waves: BTreeMap::new(),
                heroes_of_the_village: BTreeSet::new(),
                ticks_active: 0,
                center,
                started: false,
                total_health: 0.0,
                raid_omen_level: 0,
                active: true,
                groups_spawned: 0,
                post_raid_ticks: 0,
                raid_cooldown_ticks: PRE_RAID_TICKS,
                random: runtime_random(),
                num_groups: num_groups(difficulty),
                status: RaidStatus::Ongoing,
                celebration_ticks: 0,
                wave_spawn_pos: None,
            },
            runtime_random(),
        );
        raid.boss_event.lock().set_progress(0.0);
        raid
    }

    /// Vanilla's codec constructor.
    pub(crate) fn from_saved(saved: &SavedRaid) -> Self {
        let [x, y, z] = saved.center;
        Self::with_state(
            RaidState {
                leaders: BTreeMap::new(),
                waves: BTreeMap::new(),
                heroes_of_the_village: saved.heroes_of_the_village.iter().copied().collect(),
                ticks_active: saved.ticks_active,
                center: BlockPos::new(x, y, z),
                started: saved.started,
                total_health: saved.total_health,
                raid_omen_level: saved.raid_omen_level,
                active: saved.active,
                groups_spawned: saved.groups_spawned,
                post_raid_ticks: saved.post_raid_ticks,
                raid_cooldown_ticks: saved.cooldown_ticks,
                random: runtime_random(),
                num_groups: saved.group_count,
                status: saved.status,
                celebration_ticks: 0,
                wave_spawn_pos: None,
            },
            runtime_random(),
        )
    }

    /// The saved form.
    pub(crate) fn to_saved(&self) -> SavedRaid {
        let state = self.state.lock();
        SavedRaid {
            started: state.started,
            active: state.active,
            ticks_active: state.ticks_active,
            raid_omen_level: state.raid_omen_level,
            groups_spawned: state.groups_spawned,
            cooldown_ticks: state.raid_cooldown_ticks,
            post_raid_ticks: state.post_raid_ticks,
            total_health: state.total_health,
            group_count: state.num_groups,
            status: state.status,
            center: [state.center.x(), state.center.y(), state.center.z()],
            heroes_of_the_village: state.heroes_of_the_village.iter().copied().collect(),
        }
    }

    /// Vanilla `isOver`.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.state.lock().is_over()
    }

    /// Vanilla `isBetweenWaves`.
    #[must_use]
    pub fn is_between_waves(&self) -> bool {
        let state = self.state.lock();
        state.groups_spawned > 0
            && state.total_raiders_alive() == 0
            && state.raid_cooldown_ticks > 0
    }

    /// Vanilla `hasFirstWaveSpawned`.
    #[must_use]
    pub fn has_first_wave_spawned(&self) -> bool {
        self.state.lock().groups_spawned > 0
    }

    /// Vanilla `getStatus` checks.
    #[must_use]
    pub fn status(&self) -> RaidStatus {
        self.state.lock().status
    }

    /// Vanilla `isStopped`.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.status() == RaidStatus::Stopped
    }

    /// Vanilla `isVictory`.
    #[must_use]
    pub fn is_victory(&self) -> bool {
        self.status() == RaidStatus::Victory
    }

    /// Vanilla `isLoss`.
    #[must_use]
    pub fn is_loss(&self) -> bool {
        self.status() == RaidStatus::Loss
    }

    /// Vanilla `getTotalHealth`.
    #[must_use]
    pub fn total_health(&self) -> f32 {
        self.state.lock().total_health
    }

    /// Vanilla `getAllRaiders`: the raiders still loaded.
    #[must_use]
    pub fn all_raiders(&self) -> Vec<SharedEntity> {
        let members = self.state.lock().all_members();
        members
            .iter()
            .filter_map(|member| member.entity.upgrade())
            .collect()
    }

    /// Vanilla `isStarted`.
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.state.lock().started
    }

    /// Vanilla `getGroupsSpawned`.
    #[must_use]
    pub fn groups_spawned(&self) -> i32 {
        self.state.lock().groups_spawned
    }

    /// Vanilla `getRaidOmenLevel`.
    #[must_use]
    pub fn raid_omen_level(&self) -> i32 {
        self.state.lock().raid_omen_level
    }

    /// Vanilla `setRaidOmenLevel`.
    pub fn set_raid_omen_level(&self, level: i32) {
        self.state.lock().raid_omen_level = level;
    }

    /// Vanilla `getMaxRaidOmenLevel`.
    #[must_use]
    #[expect(clippy::unused_self, reason = "vanilla's overridable instance method")]
    pub const fn max_raid_omen_level(&self) -> i32 {
        MAX_RAID_OMEN_LEVEL
    }

    /// Vanilla `isActive`: the center's chunk is loaded.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.state.lock().active
    }

    /// Vanilla `getCenter`.
    #[must_use]
    pub fn center(&self) -> BlockPos {
        self.state.lock().center
    }

    /// The number of waves before any bonus wave (vanilla `numGroups`).
    #[must_use]
    pub fn group_count(&self) -> i32 {
        self.state.lock().num_groups
    }

    /// Vanilla `getTotalRaidersAlive`.
    #[must_use]
    pub fn total_raiders_alive(&self) -> usize {
        self.state.lock().total_raiders_alive()
    }

    /// Vanilla `getEnchantOdds`.
    #[must_use]
    pub fn enchant_odds(&self) -> f32 {
        let level = self.raid_omen_level();
        usize::try_from(level - 2)
            .ok()
            .and_then(|index| ENCHANT_ODDS.get(index).copied())
            .unwrap_or(0.0)
    }

    /// Vanilla `addHeroOfTheVillage`.
    pub fn add_hero_of_the_village(&self, hero: Uuid) {
        self.state.lock().heroes_of_the_village.insert(hero);
    }

    /// The heroes so far.
    #[must_use]
    pub fn heroes_of_the_village(&self) -> Vec<Uuid> {
        self.state
            .lock()
            .heroes_of_the_village
            .iter()
            .copied()
            .collect()
    }

    /// Vanilla `getLeader`: the wave's leader, while it is loaded.
    #[must_use]
    pub fn leader(&self, wave: i32) -> Option<SharedEntity> {
        let leader = self.state.lock().leaders.get(&wave).cloned()?;
        leader.entity.upgrade()
    }

    /// Vanilla `setLeader`: `raider` leads `wave` and wears the ominous banner.
    pub fn set_leader(&self, wave: i32, raider: &SharedEntity) {
        self.state
            .lock()
            .leaders
            .insert(wave, WaveMember::of(raider));
        if let Some(mob) = raider.as_mob() {
            mob.living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::Head, super::ominous_banner());
            mob.set_equipment_drop_chance(EquipmentSlot::Head, super::BANNER_DROP_CHANCE);
        }
    }

    /// Vanilla `removeLeader`.
    pub fn remove_leader(&self, wave: i32) {
        self.state.lock().leaders.remove(&wave);
    }

    /// Vanilla `stop`: the raid ends and its bar goes away.
    pub fn stop(&self) {
        {
            let mut state = self.state.lock();
            state.active = false;
            state.status = RaidStatus::Stopped;
        }
        self.boss_event.lock().remove_all_players();
    }

    /// The boss bar's progress, for tests.
    #[cfg(test)]
    pub(crate) fn bar_progress(&self) -> f32 {
        self.boss_event.lock().progress()
    }

    /// The boss bar's viewers, for tests.
    #[cfg(test)]
    pub(crate) fn bar_players(&self) -> usize {
        self.boss_event.lock().players().len()
    }

    /// Vanilla `absorbRaidOmen`: the player's raid omen raises the raid's level.
    pub fn absorb_raid_omen(&self, player: &Player) -> bool {
        let Some(effect) = player.mob_effect(vanilla_mob_effects::RAID_OMEN) else {
            return false;
        };
        let first_wave_spawned = {
            let mut state = self.state.lock();
            state.raid_omen_level =
                (state.raid_omen_level + effect.amplifier() + 1).clamp(0, MAX_RAID_OMEN_LEVEL);
            state.groups_spawned > 0
        };
        if !first_wave_spawned {
            player.award_custom_stat(&vanilla_custom_stats::RAID_TRIGGER);
            // TODO(advancements): vanilla `CriteriaTriggers.RAID_OMEN`.
        }
        true
    }

    /// Vanilla `validPlayer`: alive and standing in this raid.
    fn is_valid_player(self: &Arc<Self>, world: &World, player: &Player) -> bool {
        LivingEntity::is_alive(player)
            && world
                .raids
                .raid_at(player.block_position())
                .is_some_and(|raid| Arc::ptr_eq(&raid, self))
    }

    /// Vanilla `updatePlayers`: the bar follows the players in the raid.
    fn update_players(self: &Arc<Self>, world: &World) {
        let mut in_raid = Vec::new();
        world.players.iter_players(|_, player| {
            if self.is_valid_player(world, player) {
                in_raid.push(Arc::clone(player));
            }
            true
        });
        let mut boss_event = self.boss_event.lock();
        for player in &in_raid {
            boss_event.add_player(player);
        }
        let current = boss_event.players().to_vec();
        for player in current {
            if !in_raid.iter().any(|seen| Arc::ptr_eq(seen, &player)) {
                boss_event.remove_player(&player);
            }
        }
    }

    /// Vanilla `tick`.
    #[expect(clippy::too_many_lines, reason = "one vanilla tick, kept in its order")]
    pub fn tick(self: &Arc<Self>, world: &Arc<World>) {
        let status = self.status();
        if status == RaidStatus::Stopped {
            return;
        }
        if status != RaidStatus::Ongoing {
            self.tick_celebration(world);
            return;
        }

        let center = self.center();
        let old_active = self.is_active();
        let active = world.has_chunk_at(center);
        self.state.lock().active = active;
        if world.difficulty() == Difficulty::Peaceful {
            self.stop();
            return;
        }
        if old_active != active {
            self.boss_event.lock().set_visible(active);
        }
        if !active {
            return;
        }

        if !world.is_village(self.center()) {
            self.move_raid_center_to_nearby_village_section(world);
        }
        if !world.is_village(self.center()) {
            if self.groups_spawned() > 0 {
                self.state.lock().status = RaidStatus::Loss;
            } else {
                self.stop();
            }
        }

        let ticks_active = {
            let mut state = self.state.lock();
            state.ticks_active += 1;
            state.ticks_active
        };
        if ticks_active >= RAID_TIMEOUT_TICKS {
            self.stop();
            return;
        }

        let raiders_alive = self.total_raiders_alive();
        let has_more_waves = self.state.lock().has_more_waves();
        if raiders_alive == 0 && has_more_waves {
            let (cooldown, groups_spawned) = {
                let state = self.state.lock();
                (state.raid_cooldown_ticks, state.groups_spawned)
            };
            if cooldown <= 0 {
                if cooldown == 0 && groups_spawned > 0 {
                    self.state.lock().raid_cooldown_ticks = PRE_RAID_TICKS;
                    self.boss_event.lock().set_name(raid_name());
                    return;
                }
            } else {
                let cached = self.state.lock().wave_spawn_pos;
                let mut should_find = cached.is_none() && cooldown % NUM_SPAWN_ATTEMPTS == 0;
                if cached.is_some_and(|pos| !world.is_entity_ticking_chunk_loaded(pos)) {
                    should_find = true;
                }
                if should_find {
                    let found = self.find_random_spawn_pos(world, CACHED_SPAWN_TRIES);
                    self.state.lock().wave_spawn_pos = found;
                }
                if cooldown == PRE_RAID_TICKS || cooldown % SECOND == 0 {
                    self.update_players(world);
                }
                let cooldown = {
                    let mut state = self.state.lock();
                    state.raid_cooldown_ticks -= 1;
                    state.raid_cooldown_ticks
                };
                self.boss_event.lock().set_progress(
                    ((PRE_RAID_TICKS - cooldown) as f32 / PRE_RAID_TICKS as f32).clamp(0.0, 1.0),
                );
            }
        }

        if ticks_active % i64::from(SECOND) == 0 {
            self.update_players(world);
            self.update_raiders(world);
            let name = if raiders_alive > 0 && raiders_alive <= LOW_MOB_THRESHOLD {
                raid_name().add_children(vec![
                    TextComponent::plain(" - "),
                    TextComponent::translated(
                        translations::EVENT_MINECRAFT_RAID_RAIDERS_REMAINING
                            .message([TextComponent::plain(raiders_alive.to_string())]),
                    ),
                ])
            } else {
                raid_name()
            };
            self.boss_event.lock().set_name(name);
        }

        let mut sound_played = false;
        let mut attempt = 0;
        while self.state.lock().should_spawn_group() {
            let cached = self.state.lock().wave_spawn_pos;
            let spawn_pos = cached.or_else(|| self.find_random_spawn_pos(world, WAVE_SPAWN_TRIES));
            if let Some(spawn_pos) = spawn_pos {
                self.state.lock().started = true;
                self.spawn_group(world, spawn_pos);
                if !sound_played {
                    self.play_sound(world, spawn_pos);
                    sound_played = true;
                }
            } else {
                attempt += 1;
            }
            if attempt > NUM_SPAWN_ATTEMPTS {
                self.stop();
                break;
            }
        }

        let (started, has_more_waves) = {
            let state = self.state.lock();
            (state.started, state.has_more_waves())
        };
        if started && !has_more_waves && raiders_alive == 0 {
            let won = {
                let mut state = self.state.lock();
                if state.post_raid_ticks < POST_RAID_TICK_LIMIT {
                    state.post_raid_ticks += 1;
                    false
                } else {
                    state.status = RaidStatus::Victory;
                    true
                }
            };
            if won {
                self.reward_heroes(world);
            }
        }
    }

    /// Vanilla `tick` once the raid is over: the bar shows the outcome for 30 seconds.
    fn tick_celebration(self: &Arc<Self>, world: &Arc<World>) {
        let ticks = {
            let mut state = self.state.lock();
            state.celebration_ticks += 1;
            state.celebration_ticks
        };
        if ticks >= MAX_CELEBRATION_TICKS {
            self.stop();
            return;
        }
        if ticks % SECOND == 0 {
            self.update_players(world);
            let mut boss_event = self.boss_event.lock();
            boss_event.set_visible(true);
            if self.is_victory() {
                boss_event.set_progress(0.0);
                boss_event.set_name(TextComponent::translated(
                    translations::EVENT_MINECRAFT_RAID_VICTORY_FULL.msg(),
                ));
            } else {
                boss_event.set_name(TextComponent::translated(
                    translations::EVENT_MINECRAFT_RAID_DEFEAT_FULL.msg(),
                ));
            }
        }
    }

    /// Vanilla's victory branch: every hero gets Hero of the Village.
    fn reward_heroes(&self, world: &Arc<World>) {
        let amplifier = self.raid_omen_level() - 1;
        for hero in self.heroes_of_the_village() {
            let Some(entity) = world.get_entity_by_uuid(&hero) else {
                continue;
            };
            let Some(living) = entity.as_living_entity() else {
                continue;
            };
            if entity.is_spectator() {
                continue;
            }
            let _ = living.add_mob_effect(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::HERO_OF_THE_VILLAGE,
                    HERO_OF_THE_VILLAGE_DURATION,
                    amplifier,
                )
                .with_ambient(false)
                .with_visible(false)
                .with_show_icon(true),
            );
            if let Some(player) = world.players.get_by_entity_id(entity.id()) {
                player.award_custom_stat(&vanilla_custom_stats::RAID_WIN);
                // TODO(advancements): vanilla `CriteriaTriggers.RAID_WIN`.
            }
        }
    }

    /// Vanilla `moveRaidCenterToNearbyVillageSection`.
    fn move_raid_center_to_nearby_village_section(&self, world: &World) {
        let center = self.center();
        let nearest = SectionPos::cube(
            SectionPos::from_block_pos(center),
            NEW_CENTER_SECTION_RADIUS,
        )
        .filter(|section| world.is_village(section.center()))
        .map(|section| section.center())
        .min_by(|a, b| dist_sqr(*a, center).total_cmp(&dist_sqr(*b, center)));
        if let Some(nearest) = nearest {
            self.state.lock().center = nearest;
        }
    }

    /// Vanilla `updateRaiders`: drops raiders that left, strayed or idled away.
    fn update_raiders(&self, world: &Arc<World>) {
        let center = self.center();
        let members = self.state.lock().all_members();
        let mut to_remove = Vec::new();
        for member in members {
            let Some(entity) = member.entity.upgrade() else {
                to_remove.push((member, None));
                continue;
            };
            let Some(raider) = entity.as_raider() else {
                to_remove.push((member, None));
                continue;
            };
            let pos = entity.block_position();
            let same_world = entity
                .level()
                .is_some_and(|level| Arc::ptr_eq(&level, world));
            if entity.is_removed()
                || !same_world
                || dist_sqr(center, pos) >= RAID_REMOVAL_THRESHOLD_SQR
            {
                to_remove.push((member, Some(entity)));
            } else if entity.tick_count() > SETTLED_RAIDER_TICKS {
                let mut remove = world.get_entity_by_uuid(&member.uuid).is_none();
                if !world.is_village(pos) && raider.no_action_time() > MAX_NO_ACTION_TIME {
                    raider.set_ticks_outside_raid(raider.ticks_outside_raid() + 1);
                }
                if raider.ticks_outside_raid() >= OUTSIDE_RAID_BOUNDS_TIMEOUT {
                    remove = true;
                }
                if remove {
                    to_remove.push((member, Some(entity)));
                }
            }
        }
        for (member, entity) in to_remove {
            match entity.as_deref().and_then(Entity::as_raider) {
                Some(raider) => {
                    self.remove_from_raid(world, raider, true);
                    if raider.is_patrol_leader() {
                        self.remove_leader(raider.wave());
                    }
                }
                None => self.forget_member(member.id),
            }
        }
    }

    /// Drops a raider that is no longer loaded from every wave.
    fn forget_member(&self, id: i32) {
        let mut state = self.state.lock();
        for wave in state.waves.values_mut() {
            wave.retain(|member| member.id != id);
        }
    }

    /// Vanilla `playSound`: the raid horn, toward the raid, for everyone nearby or in it.
    fn play_sound(&self, world: &World, origin: BlockPos) {
        let seed = self.state.lock().random.next_i64();
        let raid_pos = origin.get_center();
        let in_raid = self.boss_event.lock().players().to_vec();
        world.players.iter_players(|_, player| {
            let player_pos = player.position();
            let dx = raid_pos.x - player_pos.x;
            let dz = raid_pos.z - player_pos.z;
            let distance = (dx * dx + dz * dz).sqrt();
            let x = player_pos.x + HORN_DISTANCE / distance * dx;
            let z = player_pos.z + HORN_DISTANCE / distance * dz;
            if distance <= HORN_RANGE || in_raid.iter().any(|seen| Arc::ptr_eq(seen, player)) {
                player.send_packet(CSound::new(
                    &sound_events::EVENT_RAID_HORN,
                    SoundSource::Neutral,
                    DVec3::new(x, player_pos.y, z),
                    HORN_VOLUME,
                    HORN_PITCH,
                    seed,
                ));
            }
            true
        });
    }

    /// Vanilla `spawnGroup`: the next wave, led by its first raider that can lead.
    fn spawn_group(self: &Arc<Self>, world: &Arc<World>, pos: BlockPos) {
        let mut leader_set = false;
        let (group_number, is_bonus_group) = {
            let mut state = self.state.lock();
            state.total_health = 0.0;
            (state.groups_spawned + 1, state.should_spawn_bonus_group())
        };
        let difficulty = world.get_current_difficulty_at(pos);
        for raider_type in raider_types() {
            let num_spawns = self.default_num_spawns(&raider_type, group_number, is_bonus_group)
                + self.potential_bonus_spawns(
                    &raider_type,
                    group_number,
                    difficulty.difficulty(),
                    is_bonus_group,
                );
            let mut ravagers_spawned = 0;
            for _ in 0..num_spawns {
                let Ok(entity) =
                    create_entity_instance(world, raider_type.entity_type, pos.get_bottom_center())
                else {
                    break;
                };
                let Some(raider) = entity.as_raider() else {
                    break;
                };
                if !leader_set && raider.can_be_leader() {
                    raider.set_patrol_leader(true);
                    self.set_leader(group_number, &entity);
                    leader_set = true;
                }
                self.join_raid(world, group_number, &entity, Some(pos), false);
                if raider_type.entity_type == &vanilla_entities::RAVAGER {
                    let rider_type = if group_number == num_groups(Difficulty::Normal) {
                        Some(&vanilla_entities::PILLAGER)
                    } else if group_number >= num_groups(Difficulty::Hard) {
                        Some(if ravagers_spawned == 0 {
                            &vanilla_entities::EVOKER
                        } else {
                            &vanilla_entities::VINDICATOR
                        })
                    } else {
                        None
                    };
                    ravagers_spawned += 1;
                    if let Some(rider_type) = rider_type
                        && let Ok(rider) =
                            create_entity_instance(world, rider_type, pos.get_bottom_center())
                        && rider.as_raider().is_some()
                    {
                        self.join_raid(world, group_number, &rider, Some(pos), false);
                        rider.snap_to(pos.get_bottom_center(), 0.0, 0.0);
                        let _ = start_riding_entities_with_force(&rider, &entity, false);
                    }
                }
            }
        }
        {
            let mut state = self.state.lock();
            state.wave_spawn_pos = None;
            state.groups_spawned += 1;
        }
        self.update_bossbar();
    }

    /// Vanilla `joinRaid`: `raider` joins wave `group_number`, and a new raider (not
    /// `exists`) spawns at `pos` with its raid gear.
    pub fn join_raid(
        self: &Arc<Self>,
        world: &Arc<World>,
        group_number: i32,
        raider_entity: &SharedEntity,
        pos: Option<BlockPos>,
        exists: bool,
    ) {
        let Some(raider) = raider_entity.as_raider() else {
            return;
        };
        if !self.add_wave_mob(world, group_number, raider_entity, true) {
            return;
        }
        raider.set_current_raid(Some(Arc::clone(self)));
        raider.set_wave(group_number);
        raider.set_can_join_raid(true);
        raider.set_ticks_outside_raid(0);
        if exists {
            return;
        }
        let Some(pos) = pos else {
            return;
        };
        // Vanilla `setPos` on a raider not yet in the world.
        raider_entity.set_position_local(DVec3::new(
            f64::from(pos.x()) + 0.5,
            f64::from(pos.y()) + 1.0,
            f64::from(pos.z()) + 0.5,
        ));
        let _ = raider.finalize_spawn(
            world,
            world.get_current_difficulty_at(pos),
            EntitySpawnReason::Event,
            None,
        );
        raider.apply_raid_buffs(world, group_number, false);
        raider_entity.set_on_ground(true);
        let _ = world.try_add_fresh_entity_with_passengers(Arc::clone(raider_entity));
    }

    /// Vanilla `updateBossbar`: the bar shows the wave's remaining health.
    pub fn update_bossbar(&self) {
        let health = self.health_of_living_raiders();
        let total = self.total_health();
        self.boss_event
            .lock()
            .set_progress((health / total).clamp(0.0, 1.0));
    }

    /// Vanilla `getHealthOfLivingRaiders`.
    #[must_use]
    pub fn health_of_living_raiders(&self) -> f32 {
        self.all_raiders()
            .iter()
            .filter_map(|raider| raider.as_living_entity().map(LivingEntity::get_health))
            .sum()
    }

    /// Vanilla `removeFromRaid`.
    pub fn remove_from_raid<R: Raider + ?Sized>(
        &self,
        _world: &World,
        raider: &R,
        remove_from_total_health: bool,
    ) {
        let removed = {
            let mut state = self.state.lock();
            let wave = raider.wave();
            let Some(members) = state.waves.get_mut(&wave) else {
                return;
            };
            let before = members.len();
            members.retain(|member| member.id != raider.id());
            let removed = members.len() != before;
            if removed && remove_from_total_health {
                state.total_health -= raider.get_health();
            }
            removed
        };
        if removed {
            raider.set_current_raid(None);
            self.update_bossbar();
        }
    }

    /// Vanilla `addWaveMob`: adds `raider` to `wave`, replacing a copy with its UUID.
    pub fn add_wave_mob(
        &self,
        _world: &World,
        wave: i32,
        raider: &SharedEntity,
        update_health: bool,
    ) -> bool {
        let health = raider
            .as_living_entity()
            .map_or(0.0, LivingEntity::get_health);
        {
            let mut state = self.state.lock();
            let members = state.waves.entry(wave).or_default();
            let member = WaveMember::of(raider);
            if let Some(existing) = members.iter_mut().find(|seen| seen.uuid == member.uuid) {
                *existing = member;
            } else {
                members.push(member);
            }
            if update_health {
                state.total_health += health;
            }
        }
        self.update_bossbar();
        true
    }

    /// Vanilla `getDefaultNumSpawns`.
    fn default_num_spawns(&self, raider_type: &RaiderType, wave: i32, is_bonus_wave: bool) -> i32 {
        let index = if is_bonus_wave {
            self.group_count()
        } else {
            wave
        };
        usize::try_from(index)
            .ok()
            .and_then(|index| raider_type.spawns_per_wave_before_bonus.get(index).copied())
            .unwrap_or(0)
    }

    /// Vanilla `getPotentialBonusSpawns`.
    fn potential_bonus_spawns(
        &self,
        raider_type: &RaiderType,
        wave: i32,
        difficulty: Difficulty,
        is_bonus_wave: bool,
    ) -> i32 {
        let is_easy = difficulty == Difficulty::Easy;
        let is_normal = difficulty == Difficulty::Normal;
        let mut state = self.state.lock();
        let bonus_spawns = if raider_type.entity_type == &vanilla_entities::VINDICATOR
            || raider_type.entity_type == &vanilla_entities::PILLAGER
        {
            if is_easy {
                state.random.next_i32_bounded(2)
            } else if is_normal {
                1
            } else {
                2
            }
        } else if raider_type.entity_type == &vanilla_entities::WITCH {
            if is_easy || wave <= 2 || wave == 4 {
                return 0;
            }
            1
        } else if raider_type.entity_type == &vanilla_entities::RAVAGER {
            i32::from(!is_easy && is_bonus_wave)
        } else {
            return 0;
        };
        if bonus_spawns > 0 {
            state.random.next_i32_bounded(bonus_spawns + 1)
        } else {
            0
        }
    }

    /// Vanilla `findRandomSpawnPos`: a spot around the village, closer in as the wave
    /// nears, where a ravager could stand.
    fn find_random_spawn_pos(&self, world: &Arc<World>, max_tries: i32) -> Option<BlockPos> {
        let (seconds_remaining, center, start_angle) = {
            let mut state = self.state.lock();
            (
                state.raid_cooldown_ticks / SECOND,
                state.center,
                state.random.next_f32() * TAU,
            )
        };
        let how_far = HOW_FAR_PER_SECOND * seconds_remaining as f32 - HOW_FAR_OFFSET;
        for i in 0..max_tries {
            let angle = start_angle + PI * i as f32 / 8.0;
            let (jitter_x, jitter_z) = {
                let mut state = self.state.lock();
                (
                    state.random.next_i32_bounded(SPAWN_JITTER),
                    state.random.next_i32_bounded(SPAWN_JITTER),
                )
            };
            let x = center.x()
                + (angle.cos() * VILLAGE_SEARCH_RADIUS * how_far).floor() as i32
                + jitter_x * how_far.floor() as i32;
            let z = center.z()
                + (angle.sin() * VILLAGE_SEARCH_RADIUS * how_far).floor() as i32
                + jitter_z * how_far.floor() as i32;
            let y = world.level_height_at(HeightmapType::WorldSurface, x, z);
            if (y - center.y()).abs() > VALID_RAID_RADIUS {
                continue;
            }
            let spawn_pos = BlockPos::new(x, y, z);
            if world.is_village(spawn_pos)
                && seconds_remaining > ALLOW_SPAWNING_WITHIN_VILLAGE_SECONDS
            {
                continue;
            }
            if world.has_chunks_at(
                x - SPAWN_AREA_RADIUS,
                z - SPAWN_AREA_RADIUS,
                x + SPAWN_AREA_RADIUS,
                z + SPAWN_AREA_RADIUS,
            ) && world.is_entity_ticking_chunk_loaded(spawn_pos)
                && (SpawnPlacements::is_spawn_position_ok(
                    &vanilla_entities::RAVAGER,
                    world,
                    spawn_pos,
                ) || world.get_block_state(spawn_pos.below()).get_block()
                    == &vanilla_blocks::SNOW
                    && world.get_block_state(spawn_pos).is_air())
            {
                return Some(spawn_pos);
            }
        }
        None
    }
}
