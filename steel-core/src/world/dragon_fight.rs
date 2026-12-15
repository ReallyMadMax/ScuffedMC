//! Vanilla `EnderDragonFight`: the End's boss fight. It spawns the dragon, tracks its
//! health on a boss bar, counts the pillar crystals, opens the exit portal and a new
//! gateway when the dragon dies, and runs the respawn ritual. Saved as
//! `data/ender_dragon_fight.toml`.

use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

use glam::DVec3;
use serde::{Deserialize, Serialize};
use steel_protocol::packets::game::{BossBarColor, BossBarOverlay, BossBarProperties};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::feature::{ConfiguredFeature, EndSpike, EndSpikeConfiguration};
use steel_registry::{
    REGISTRY, level_events, vanilla_block_entity_types, vanilla_blocks,
    vanilla_configured_features, vanilla_entities,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::worldgen_random::WorldgenRandom;
use steel_utils::saved_data::{SavedDataManager, names as saved_data_names};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Direction, Downcast as _, WorldAabb, translations};
use text_components::TextComponent;
use uuid::Uuid;

use super::block_pattern::{BlockInWorld, BlockPattern, BlockPatternBuilder};
use super::boss_event::ServerBossEvent;
use super::explosion::{ExplosionInteraction, ExplosionOptions};
use super::{LevelReader as _, World};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{DragonPhase, EndCrystalEntity, EnderDragonEntity};
use crate::entity::{ENTITIES, Entity, LivingEntity as _, RemovalReason, SharedEntity};
use crate::worldgen::feature::FeatureDecorationRunner;

/// Vanilla `MAX_TICKS_BEFORE_DRAGON_RESPAWN`.
const MAX_TICKS_BEFORE_DRAGON_RESPAWN: i32 = 1200;
/// Vanilla `TIME_BETWEEN_CRYSTAL_SCANS`.
const TIME_BETWEEN_CRYSTAL_SCANS: i32 = 100;
/// Vanilla `TIME_BETWEEN_PLAYER_SCANS`.
const TIME_BETWEEN_PLAYER_SCANS: i32 = 20;
/// Vanilla's first player scan runs on the first tick.
const INITIAL_PLAYER_SCAN_TICKS: i32 = 21;
/// Vanilla `ARENA_SIZE_CHUNKS`.
const ARENA_SIZE_CHUNKS: i32 = 8;
/// Vanilla `ARENA_TICKET_LEVEL`.
const ARENA_TICKET_RADIUS: u8 = 9;
/// Vanilla `GATEWAY_COUNT`.
const GATEWAY_COUNT: i32 = 20;
/// Vanilla `GATEWAY_DISTANCE`.
const GATEWAY_DISTANCE: f64 = 96.0;
/// Vanilla `spawnNewGateway`: gateways sit at y 75.
const GATEWAY_Y: i32 = 75;
/// Vanilla `DRAGON_SPAWN_Y`.
pub const DRAGON_SPAWN_Y: i32 = 128;
/// Vanilla `validPlayer`: players this close to the spawn point see the bar.
const PLAYER_RANGE: f64 = 192.0;
/// Vanilla `spawnExitPortal`: the portal never sinks below y 63...
const MIN_EXIT_PORTAL_Y: i32 = 63;
/// Vanilla `respawnDragon`: crystals stand three blocks out from the portal centre.
const RESPAWN_CRYSTAL_DISTANCE: i32 = 3;
/// Vanilla `DragonRespawnStage` timings.
const PREPARING_DURATION: i32 = 100;
const PREPARING_ROAR_TICKS: [i32; 4] = [0, 50, 51, 52];
const PREPARING_FINAL_ROAR: i32 = 95;
const PILLAR_INTERVAL: i32 = 40;
const PILLAR_CLEAR_RADIUS: i32 = 10;
const PILLAR_EXPLOSION_RADIUS: f32 = 5.0;
const PILLAR_FEATURE_Y: i32 = 45;
const SUMMONING_DURATION: i32 = 100;
const SUMMONING_ROAR_START: i32 = 80;
const SUMMONING_EARLY_ROAR_END: i32 = 5;
const CRYSTAL_EXPLOSION_RADIUS: f32 = 6.0;
/// Vanilla `exitPortalPattern.getBlock(3, 3, 3)`: the portal's centre.
const EXIT_PORTAL_CENTRE: i32 = 3;

/// Where every respawn beam meets: vanilla `new BlockPos(0, 128, 0)`.
const BEAM_TARGET: BlockPos = BlockPos::new(0, DRAGON_SPAWN_Y, 0);

/// Vanilla `exitPortalPattern`: the bedrock podium of the exit portal.
static EXIT_PORTAL_PATTERN: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&[
            "       ", "       ", "       ", "   #   ", "       ", "       ", "       ",
        ])
        .aisle(&[
            "       ", "       ", "       ", "   #   ", "       ", "       ", "       ",
        ])
        .aisle(&[
            "       ", "       ", "       ", "   #   ", "       ", "       ", "       ",
        ])
        .aisle(&[
            "  ###  ", " #   # ", "#     #", "#  #  #", "#     #", " #   # ", "  ###  ",
        ])
        .aisle(&[
            "       ", "  ###  ", " ##### ", " ##### ", " ##### ", "  ###  ", "       ",
        ])
        .where_(
            '#',
            BlockInWorld::has_state(|state| state.get_block() == &vanilla_blocks::BEDROCK),
        )
        .build()
});

/// Vanilla `DragonRespawnStage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DragonRespawnStage {
    /// The crystals light up.
    Start,
    /// The beam roars at the sky.
    PreparingToSummonPillars,
    /// The pillars are rebuilt one by one.
    SummoningPillars,
    /// The dragon is called.
    SummoningDragon,
    /// Done.
    End,
}

/// The saved fight (vanilla `EnderDragonFight.CODEC`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedFight {
    needs_state_scanning: bool,
    dragon_killed: bool,
    previously_killed: bool,
    respawn_stage: Option<DragonRespawnStage>,
    respawn_time: i32,
    dragon_uuid: Option<Uuid>,
    exit_portal_location: Option<[i32; 3]>,
    gateways: Vec<i32>,
    respawn_crystals: Vec<Uuid>,
}

impl Default for SavedFight {
    fn default() -> Self {
        Self {
            needs_state_scanning: true,
            dragon_killed: false,
            previously_killed: false,
            respawn_stage: None,
            respawn_time: 0,
            dragon_uuid: None,
            exit_portal_location: None,
            gateways: Vec::new(),
            respawn_crystals: Vec::new(),
        }
    }
}

struct FightState {
    ticks_since_dragon_seen: i32,
    alive_crystals: i32,
    ticks_since_crystals_scanned: i32,
    ticks_since_last_player_scan: i32,
    dragon_killed: bool,
    previously_killed: bool,
    skip_arena_loaded_check: bool,
    dragon_uuid: Option<Uuid>,
    needs_state_scanning: bool,
    exit_portal_location: Option<BlockPos>,
    respawn_stage: Option<DragonRespawnStage>,
    respawn_time: i32,
    respawn_crystals: Vec<Uuid>,
    gateways: Vec<i32>,
}

/// Vanilla `EnderDragonFight`.
pub struct EnderDragonFight {
    state: SyncMutex<FightState>,
    boss_event: SyncMutex<ServerBossEvent>,
    origin: BlockPos,
}

/// Vanilla `EnderDragonFight.getPodiumLocation`.
#[must_use]
pub const fn podium_location(origin: BlockPos) -> BlockPos {
    origin
}

/// Vanilla `getHeight(type, x, z)` on the live world.
fn surface_y(world: &World, heightmap: HeightmapType, x: i32, z: i32) -> i32 {
    world
        .height_at(heightmap, x, z)
        .unwrap_or_else(|| world.get_min_y())
}

/// The world-space box at `pos`.
fn block_box(pos: BlockPos) -> WorldAabb {
    WorldAabb::encapsulating_full_blocks(pos, pos)
}

/// Vanilla `DimensionType.MIN_Y` and `MAX_Y`: the tallest any world can be.
const DIMENSION_MIN_Y: i32 = -2032;
const DIMENSION_MAX_Y: i32 = 2031;

/// Vanilla `EndSpike.getTopBoundingBox`: the spike's column through any world height.
fn spike_top_box(spike: &EndSpike) -> WorldAabb {
    WorldAabb::new(
        f64::from(spike.center_x - spike.radius),
        f64::from(DIMENSION_MIN_Y),
        f64::from(spike.center_z - spike.radius),
        f64::from(spike.center_x + spike.radius),
        f64::from(DIMENSION_MAX_Y),
        f64::from(spike.center_z + spike.radius),
    )
}

fn end_crystals_in(world: &World, area: &WorldAabb) -> Vec<SharedEntity> {
    world.get_entities_of_class_matching(area, |entity| {
        entity.entity_type() == &vanilla_entities::END_CRYSTAL
    })
}

fn set_beam_target(crystal: &SharedEntity, target: Option<BlockPos>) {
    if let Some(crystal) = crystal.downcast_ref::<EndCrystalEntity>() {
        crystal.set_beam_target(target);
    }
}

impl EnderDragonFight {
    fn from_saved(saved: SavedFight, seed: i64, origin: BlockPos) -> Self {
        let mut gateways = saved.gateways;
        if gateways.is_empty() {
            gateways = (0..GATEWAY_COUNT).collect();
            let mut random = LegacyRandom::from_seed(seed as u64);
            for bound in (2..=gateways.len()).rev() {
                let swap_to = random.next_i32_bounded(bound as i32) as usize;
                gateways.swap(bound - 1, swap_to);
            }
        }
        let mut boss_event = ServerBossEvent::new(
            Uuid::new_v4(),
            TextComponent::translated(translations::ENTITY_MINECRAFT_ENDER_DRAGON.msg()),
            BossBarColor::Pink,
            BossBarOverlay::Progress,
        );
        boss_event.set_properties(BossBarProperties {
            darken_screen: false,
            play_music: true,
            create_world_fog: true,
        });
        Self {
            state: SyncMutex::new(FightState {
                ticks_since_dragon_seen: 0,
                alive_crystals: 0,
                ticks_since_crystals_scanned: 0,
                ticks_since_last_player_scan: INITIAL_PLAYER_SCAN_TICKS,
                dragon_killed: saved.dragon_killed,
                previously_killed: saved.previously_killed,
                skip_arena_loaded_check: false,
                dragon_uuid: saved.dragon_uuid,
                needs_state_scanning: saved.needs_state_scanning,
                exit_portal_location: saved
                    .exit_portal_location
                    .map(|[x, y, z]| BlockPos::new(x, y, z)),
                respawn_stage: saved.respawn_stage,
                respawn_time: saved.respawn_time,
                respawn_crystals: saved.respawn_crystals,
                gateways,
            }),
            boss_event: SyncMutex::new(boss_event),
            origin,
        }
    }

    /// Vanilla `createDefault` plus `init(level, seed, BlockPos.ZERO)`.
    #[must_use]
    pub fn new_default(seed: i64) -> Self {
        Self::from_saved(SavedFight::default(), seed, BlockPos::ZERO)
    }

    pub(crate) fn to_saved(&self) -> SavedFight {
        let state = self.state.lock();
        SavedFight {
            needs_state_scanning: state.needs_state_scanning,
            dragon_killed: state.dragon_killed,
            previously_killed: state.previously_killed,
            respawn_stage: state.respawn_stage,
            respawn_time: state.respawn_time,
            dragon_uuid: state.dragon_uuid,
            exit_portal_location: state
                .exit_portal_location
                .map(|pos| [pos.x(), pos.y(), pos.z()]),
            gateways: state.gateways.clone(),
            respawn_crystals: state.respawn_crystals.clone(),
        }
    }

    /// Loads the world's fight, or a fresh one.
    pub(crate) async fn load(saved_data: &SavedDataManager, seed: i64) -> Self {
        match saved_data
            .load_or_default::<SavedFight>(saved_data_names::ENDER_DRAGON_FIGHT)
            .await
        {
            Ok(saved) => Self::from_saved(saved, seed, BlockPos::ZERO),
            Err(error) => {
                log::error!("Failed to load the ender dragon fight: {error}");
                Self::new_default(seed)
            }
        }
    }

    /// Writes a fight snapshotted by [`Self::to_saved`], returning whether it succeeded.
    pub(crate) async fn write(saved_data: &SavedDataManager, saved: &SavedFight) -> bool {
        let result = saved_data
            .save(saved_data_names::ENDER_DRAGON_FIGHT, saved)
            .await;
        if let Err(error) = &result {
            log::error!("Failed to save the ender dragon fight: {error}");
        }
        result.is_ok()
    }

    /// Vanilla `skipArenaLoadedCheck`, for tests.
    pub fn skip_arena_loaded_check(&self) {
        self.state.lock().skip_arena_loaded_check = true;
    }

    /// Vanilla `aliveCrystals`.
    #[must_use]
    pub fn alive_crystals(&self) -> i32 {
        self.state.lock().alive_crystals
    }

    /// Vanilla `dragonUUID`.
    #[must_use]
    pub fn dragon_uuid(&self) -> Option<Uuid> {
        self.state.lock().dragon_uuid
    }

    /// Vanilla `hasPreviouslyKilledDragon`.
    #[must_use]
    pub fn has_previously_killed_dragon(&self) -> bool {
        self.state.lock().previously_killed
    }

    /// Whether the dragon is dead and gone.
    #[must_use]
    pub fn is_dragon_killed(&self) -> bool {
        self.state.lock().dragon_killed
    }

    /// The gateways still to open, the last one next.
    #[must_use]
    pub fn remaining_gateways(&self) -> Vec<i32> {
        self.state.lock().gateways.clone()
    }

    /// Vanilla `exitPortalLocation`.
    #[must_use]
    pub fn exit_portal_location(&self) -> Option<BlockPos> {
        self.state.lock().exit_portal_location
    }

    /// The running respawn stage.
    #[must_use]
    pub fn respawn_stage(&self) -> Option<DragonRespawnStage> {
        self.state.lock().respawn_stage
    }

    /// The boss bar's progress.
    #[must_use]
    pub fn boss_bar_progress(&self) -> f32 {
        self.boss_event.lock().progress()
    }

    /// Vanilla `tick`.
    pub fn tick(&self, world: &Arc<World>) {
        let dragon_killed = self.state.lock().dragon_killed;
        self.boss_event.lock().set_visible(!dragon_killed);
        let scan_players = {
            let mut state = self.state.lock();
            state.ticks_since_last_player_scan += 1;
            let scan = state.ticks_since_last_player_scan >= TIME_BETWEEN_PLAYER_SCANS;
            if scan {
                state.ticks_since_last_player_scan = 0;
            }
            scan
        };
        if scan_players {
            self.update_players(world);
        }
        let origin_chunk = ChunkPos::new(0, 0);
        if self.boss_event.lock().players().is_empty() {
            world
                .chunk_map
                .remove_dragon_ticket(origin_chunk, ARENA_TICKET_RADIUS);
            return;
        }
        world
            .chunk_map
            .place_dragon_ticket(origin_chunk, ARENA_TICKET_RADIUS);
        if !self.is_arena_loaded(world) {
            return;
        }
        if self.state.lock().needs_state_scanning {
            self.scan_state(world);
            self.state.lock().needs_state_scanning = false;
        }
        if !self.tick_respawn(world) {
            return;
        }
        if self.state.lock().dragon_killed {
            return;
        }
        let find_dragon = {
            let mut state = self.state.lock();
            state.ticks_since_dragon_seen += 1;
            let find = state.dragon_uuid.is_none()
                || state.ticks_since_dragon_seen >= MAX_TICKS_BEFORE_DRAGON_RESPAWN;
            if find {
                state.ticks_since_dragon_seen = 0;
            }
            find
        };
        if find_dragon {
            self.find_or_create_dragon(world);
        }
        let scan_crystals = {
            let mut state = self.state.lock();
            state.ticks_since_crystals_scanned += 1;
            state.ticks_since_crystals_scanned >= TIME_BETWEEN_CRYSTAL_SCANS
        };
        if scan_crystals {
            self.update_crystal_count(world);
        }
    }

    /// The respawn ritual's tick, with the crystals it still has. Returns `false` when
    /// the ritual lost all its crystals and the fight's tick stops, as in vanilla.
    fn tick_respawn(&self, world: &Arc<World>) -> bool {
        let Some(current) = self.state.lock().respawn_stage else {
            return true;
        };
        let uuids = self.state.lock().respawn_crystals.clone();
        let crystals: Vec<SharedEntity> = uuids
            .iter()
            .filter_map(|uuid| world.get_entity_by_uuid(uuid))
            .filter(|entity| entity.entity_type() == &vanilla_entities::END_CRYSTAL)
            .collect();
        if crystals.is_empty() {
            self.abort_respawn_sequence(world);
            return false;
        }
        let time = {
            let mut state = self.state.lock();
            let time = state.respawn_time;
            state.respawn_time += 1;
            time
        };
        self.tick_respawn_stage(world, current, &crystals, time);
        true
    }

    /// Vanilla `isArenaLoaded`. Vanilla's chunk check only covers the arena's `z = 8`
    /// row, and Steel keeps that.
    fn is_arena_loaded(&self, world: &World) -> bool {
        if self.state.lock().skip_arena_loaded_check {
            return true;
        }
        let origin = ChunkPos::from_block_pos(self.origin);
        let z = origin.0.y + ARENA_SIZE_CHUNKS;
        for x in -ARENA_SIZE_CHUNKS + origin.0.x..=ARENA_SIZE_CHUNKS + origin.0.x {
            if !world
                .chunk_map
                .is_block_ticking_full_chunk_simulated(ChunkPos::new(x, z))
            {
                return false;
            }
        }
        (-1..=1).all(|dx| {
            (-1..=1).all(|dz| {
                world
                    .entity_manager()
                    .are_entities_loaded(ChunkPos::new(origin.0.x + dx, origin.0.y + dz))
            })
        })
    }

    /// Vanilla `updatePlayers`: the bar shows to living players near the spawn point.
    fn update_players(&self, world: &World) {
        let centre = DVec3::new(
            f64::from(self.origin.x()),
            f64::from(DRAGON_SPAWN_Y + self.origin.y()),
            f64::from(self.origin.z()),
        );
        let mut valid = Vec::new();
        world.players.iter_players(|_, player| {
            if Entity::is_alive(player.as_ref())
                && player.position().distance_squared(centre) < PLAYER_RANGE * PLAYER_RANGE
            {
                valid.push(Arc::clone(player));
            }
            true
        });
        let mut boss_event = self.boss_event.lock();
        for player in &valid {
            boss_event.add_player(player);
        }
        let stale: Vec<_> = boss_event
            .players()
            .iter()
            .filter(|player| !valid.iter().any(|valid| Arc::ptr_eq(valid, player)))
            .cloned()
            .collect();
        for player in &stale {
            boss_event.remove_player(player);
        }
    }

    /// Vanilla `scanState`: works out an old world's fight from its blocks and dragons.
    fn scan_state(&self, world: &Arc<World>) {
        log::info!("Scanning for legacy world dragon fight...");
        let active_portal = Self::has_active_exit_portal(world);
        if active_portal {
            log::info!("Found that the dragon has been killed in this world already.");
            self.state.lock().previously_killed = true;
        } else {
            log::info!("Found that the dragon has not yet been killed in this world.");
            self.state.lock().previously_killed = false;
            if self.find_exit_portal(world).is_none() {
                self.spawn_exit_portal(world, false);
            }
        }
        let dragons = Self::dragons(world);
        if let Some(dragon) = dragons.first() {
            log::info!("Found that there's a dragon still alive ({})", dragon.id());
            let mut state = self.state.lock();
            state.dragon_uuid = Some(dragon.uuid());
            state.dragon_killed = false;
            if !active_portal {
                log::info!("But we didn't have a portal, let's remove it.");
                state.dragon_uuid = None;
                drop(state);
                dragon.set_removed(RemovalReason::Discarded);
            }
        } else {
            self.state.lock().dragon_killed = true;
        }
        let mut state = self.state.lock();
        if !state.previously_killed && state.dragon_killed {
            state.dragon_killed = false;
        }
    }

    /// Vanilla `ServerLevel.getDragons`: every loaded live dragon.
    fn dragons(world: &World) -> Vec<SharedEntity> {
        world
            .entity_manager()
            .get_accessible_entities()
            .into_iter()
            .filter(|entity| {
                entity.entity_type() == &vanilla_entities::ENDER_DRAGON && entity.is_alive()
            })
            .collect()
    }

    /// Vanilla `findOrCreateDragon`.
    fn find_or_create_dragon(&self, world: &Arc<World>) {
        if let Some(dragon) = Self::dragons(world).first() {
            log::debug!("Haven't seen our dragon, but found another one to use.");
            self.state.lock().dragon_uuid = Some(dragon.uuid());
        } else {
            log::debug!("Haven't seen the dragon, respawning it");
            let _ = self.create_new_dragon(world);
        }
    }

    /// Vanilla `setRespawnStage`.
    fn set_respawn_stage(&self, world: &Arc<World>, next: DragonRespawnStage) {
        {
            let mut state = self.state.lock();
            if state.respawn_stage.is_none() {
                log::error!("Dragon respawn isn't in progress, can't skip ahead in the animation.");
                return;
            }
            state.respawn_time = 0;
            if next != DragonRespawnStage::End {
                state.respawn_stage = Some(next);
                return;
            }
            state.respawn_stage = None;
            state.dragon_killed = false;
        }
        // TODO(advancements): vanilla triggers `SUMMONED_ENTITY` for the bar's players.
        let _ = self.create_new_dragon(world);
    }

    /// Vanilla `hasActiveExitPortal`: any end portal block entity near the centre.
    fn has_active_exit_portal(world: &World) -> bool {
        for x in -ARENA_SIZE_CHUNKS..=ARENA_SIZE_CHUNKS {
            for z in -ARENA_SIZE_CHUNKS..=ARENA_SIZE_CHUNKS {
                let Some(block_entities) = world.block_entities_in_chunk(ChunkPos::new(x, z))
                else {
                    continue;
                };
                if block_entities.iter().any(|block_entity| {
                    block_entity.get_type() == &vanilla_block_entity_types::END_PORTAL
                }) {
                    return true;
                }
            }
        }
        false
    }

    /// Vanilla `findExitPortal`: the bedrock podium's centre, from an end portal block
    /// entity or by scanning down the podium's column.
    fn find_exit_portal(&self, world: &World) -> Option<BlockPos> {
        let origin = ChunkPos::from_block_pos(self.origin);
        for x in -ARENA_SIZE_CHUNKS + origin.0.x..=ARENA_SIZE_CHUNKS + origin.0.x {
            for z in -ARENA_SIZE_CHUNKS + origin.0.y..=ARENA_SIZE_CHUNKS + origin.0.y {
                let Some(block_entities) = world.block_entities_in_chunk(ChunkPos::new(x, z))
                else {
                    continue;
                };
                for block_entity in block_entities {
                    if block_entity.get_type() != &vanilla_block_entity_types::END_PORTAL {
                        continue;
                    }
                    if let Some(centre) =
                        Self::match_exit_portal(world, block_entity.get_block_pos())
                    {
                        self.remember_exit_portal(centre);
                        return Some(centre);
                    }
                }
            }
        }
        let podium = podium_location(self.origin);
        let max_y = surface_y(world, HeightmapType::MotionBlocking, podium.x(), podium.z());
        for y in (world.min_y()..=max_y).rev() {
            if let Some(centre) =
                Self::match_exit_portal(world, BlockPos::new(podium.x(), y, podium.z()))
            {
                self.remember_exit_portal(centre);
                return Some(centre);
            }
        }
        None
    }

    fn match_exit_portal(world: &World, pos: BlockPos) -> Option<BlockPos> {
        EXIT_PORTAL_PATTERN.find(world, pos).map(|found| {
            found
                .get_block(EXIT_PORTAL_CENTRE, EXIT_PORTAL_CENTRE, EXIT_PORTAL_CENTRE)
                .pos()
        })
    }

    fn remember_exit_portal(&self, centre: BlockPos) {
        self.state.lock().exit_portal_location.get_or_insert(centre);
    }

    /// Vanilla `updateCrystalCount`: crystals still on the pillars.
    fn update_crystal_count(&self, world: &World) {
        let spikes = FeatureDecorationRunner::end_spikes_for_level(world.seed());
        let alive = spikes
            .iter()
            .map(|spike| end_crystals_in(world, &spike_top_box(spike)).len() as i32)
            .sum();
        let mut state = self.state.lock();
        state.ticks_since_crystals_scanned = 0;
        state.alive_crystals = alive;
        log::debug!("Found {alive} end crystals still alive");
    }

    /// Vanilla `setDragonKilled`: the portal opens, a gateway appears, and the first
    /// dragon leaves its egg.
    pub fn set_dragon_killed(&self, world: &Arc<World>, dragon: &EnderDragonEntity) {
        if self.dragon_uuid() != Some(dragon.uuid()) {
            return;
        }
        {
            let mut boss_event = self.boss_event.lock();
            boss_event.set_progress(0.0);
            boss_event.set_visible(false);
        }
        self.spawn_exit_portal(world, true);
        self.spawn_new_gateway(world);
        if !self.has_previously_killed_dragon() {
            let podium = podium_location(self.origin);
            let egg = BlockPos::new(
                podium.x(),
                surface_y(world, HeightmapType::MotionBlocking, podium.x(), podium.z()),
                podium.z(),
            );
            let _ = world.set_block(
                egg,
                vanilla_blocks::DRAGON_EGG.default_state(),
                UpdateFlags::UPDATE_ALL,
            );
        }
        let mut state = self.state.lock();
        state.previously_killed = true;
        state.dragon_killed = true;
    }

    /// Vanilla `spawnNewGateway`: the next gateway in the ring.
    fn spawn_new_gateway(&self, world: &Arc<World>) {
        let Some(gateway) = self.state.lock().gateways.pop() else {
            return;
        };
        let angle = 2.0 * (-PI + (PI / f64::from(GATEWAY_COUNT)) * f64::from(gateway));
        let pos = BlockPos::new(
            (GATEWAY_DISTANCE * angle.cos()).floor() as i32,
            GATEWAY_Y,
            (GATEWAY_DISTANCE * angle.sin()).floor() as i32,
        );
        world.level_event(level_events::ANIMATION_END_GATEWAY_SPAWN, pos, 0, None);
        Self::place_feature(
            world,
            &vanilla_configured_features::END_GATEWAY_DELAYED,
            pos,
        );
    }

    fn place_feature(world: &Arc<World>, feature: &ConfiguredFeature, pos: BlockPos) -> bool {
        let mut random = WorldgenRandom::from_seed(rand::random());
        FeatureDecorationRunner::place_configured_feature_in_world(
            world,
            &REGISTRY,
            &mut random,
            feature,
            pos,
        )
    }

    /// Vanilla `spawnExitPortal`: the podium, lit or dark, over the bedrock column.
    fn spawn_exit_portal(&self, world: &Arc<World>, activated: bool) {
        let location = {
            let known = self.state.lock().exit_portal_location;
            known.unwrap_or_else(|| {
                let podium = podium_location(self.origin);
                let mut location = BlockPos::new(
                    podium.x(),
                    surface_y(
                        world,
                        HeightmapType::MotionBlockingNoLeaves,
                        podium.x(),
                        podium.z(),
                    ),
                    podium.z(),
                )
                .below();
                while world.get_block_state(location).get_block() == &vanilla_blocks::BEDROCK
                    && location.y() > MIN_EXIT_PORTAL_Y
                {
                    location = location.below();
                }
                let location = BlockPos::new(
                    location.x(),
                    location.y().max(world.min_y() + 1),
                    location.z(),
                );
                self.state.lock().exit_portal_location = Some(location);
                location
            })
        };
        let feature = if activated {
            &vanilla_configured_features::END_PODIUM_ACTIVE
        } else {
            &vanilla_configured_features::END_PODIUM_INACTIVE
        };
        let _ = Self::place_feature(world, feature, location);
    }

    /// Vanilla `createNewDragon`: a dragon high over the podium, circling.
    fn create_new_dragon(&self, world: &Arc<World>) -> Option<SharedEntity> {
        let position = DVec3::new(
            f64::from(self.origin.x()),
            f64::from(DRAGON_SPAWN_Y + self.origin.y()),
            f64::from(self.origin.z()),
        );
        let entity = ENTITIES.create(
            &vanilla_entities::ENDER_DRAGON,
            position,
            Arc::downgrade(world),
        )?;
        let dragon = entity.downcast_ref::<EnderDragonEntity>()?;
        dragon.set_in_fight(true);
        dragon.set_fight_origin(self.origin);
        dragon.set_phase(DragonPhase::HoldingPattern);
        let yaw = rand::random::<f32>() * 360.0;
        dragon.snap_to(position, yaw, 0.0);
        if let Err(error) = world.try_add_fresh_entity_with_passengers(Arc::clone(&entity)) {
            log::warn!("Failed to spawn the ender dragon: {error}");
            return None;
        }
        self.state.lock().dragon_uuid = Some(entity.uuid());
        Some(entity)
    }

    /// Vanilla `updateDragon`: the bar follows our dragon's health and name.
    pub fn update_dragon(&self, dragon: &EnderDragonEntity) {
        if self.dragon_uuid() != Some(dragon.uuid()) {
            return;
        }
        let mut boss_event = self.boss_event.lock();
        boss_event.set_progress(dragon.get_health() / dragon.get_max_health());
        if let Some(name) = dragon.custom_name() {
            boss_event.set_name(name);
        }
        drop(boss_event);
        self.state.lock().ticks_since_dragon_seen = 0;
    }

    /// Vanilla `onCrystalDestroyed`: a respawn crystal breaking calls the ritual off;
    /// a pillar crystal breaking angers the dragon.
    pub fn on_crystal_destroyed(
        &self,
        world: &Arc<World>,
        crystal: &SharedEntity,
        source: &DamageSource,
    ) {
        let respawn_crystal = {
            let state = self.state.lock();
            state.respawn_stage.is_some() && state.respawn_crystals.contains(&crystal.uuid())
        };
        if respawn_crystal {
            self.abort_respawn_sequence(world);
            return;
        }
        self.update_crystal_count(world);
        let Some(uuid) = self.dragon_uuid() else {
            return;
        };
        if let Some(dragon) = world.get_entity_by_uuid(&uuid)
            && let Some(dragon) = dragon.downcast_ref::<EnderDragonEntity>()
        {
            dragon.on_crystal_destroyed(world, crystal, crystal.block_position(), source);
        }
    }

    /// Vanilla `abortRespawnSequence`.
    fn abort_respawn_sequence(&self, world: &Arc<World>) {
        log::debug!("Aborting respawn sequence");
        {
            let mut state = self.state.lock();
            state.respawn_stage = None;
            state.respawn_time = 0;
        }
        Self::reset_spike_crystals(world);
        self.spawn_exit_portal(world, true);
    }

    /// Vanilla `tryRespawn`: four crystals around the open portal start the ritual.
    pub fn try_respawn(&self, world: &Arc<World>) {
        {
            let state = self.state.lock();
            if !state.dragon_killed || state.respawn_stage.is_some() {
                return;
            }
        }
        let location = if let Some(location) = self.exit_portal_location() {
            location
        } else {
            log::debug!("Tried to respawn, but need to find the portal first.");
            if self.find_exit_portal(world).is_none() {
                log::debug!("Couldn't find a portal, so we made one.");
                self.spawn_exit_portal(world, true);
            } else {
                log::debug!("Found the exit portal & saved its location for next time.");
            }
            let Some(location) = self.exit_portal_location() else {
                return;
            };
            location
        };
        let centre = location.above();
        let mut crystals = Vec::new();
        for direction in [
            Direction::North,
            Direction::East,
            Direction::South,
            Direction::West,
        ] {
            let found = end_crystals_in(
                world,
                &block_box(centre.relative_n(direction, RESPAWN_CRYSTAL_DISTANCE)),
            );
            if found.is_empty() {
                return;
            }
            crystals.extend(found);
        }
        log::debug!("Found all crystals, respawning dragon.");
        self.respawn_dragon(world, &crystals);
    }

    /// Vanilla `respawnDragon`: closes the exit portal and starts the ritual.
    fn respawn_dragon(&self, world: &Arc<World>, crystals: &[SharedEntity]) {
        {
            let state = self.state.lock();
            if !state.dragon_killed || state.respawn_stage.is_some() {
                return;
            }
        }
        while let Some(centre) = self.find_exit_portal(world) {
            if !Self::close_exit_portal(world, centre) {
                break;
            }
        }
        {
            let mut state = self.state.lock();
            state.respawn_stage = Some(DragonRespawnStage::Start);
            state.respawn_time = 0;
        }
        self.spawn_exit_portal(world, false);
        self.state.lock().respawn_crystals =
            crystals.iter().map(|crystal| crystal.uuid()).collect();
    }

    /// Vanilla `respawnDragon`'s loop body: the portal's bedrock and portal blocks turn
    /// to end stone. Returns whether anything changed.
    fn close_exit_portal(world: &Arc<World>, centre: BlockPos) -> bool {
        let Some(found) = EXIT_PORTAL_PATTERN.find(world.as_ref(), centre) else {
            return false;
        };
        let positions: Vec<BlockPos> = (0..EXIT_PORTAL_PATTERN.width())
            .flat_map(|x| {
                (0..EXIT_PORTAL_PATTERN.height())
                    .flat_map(move |y| (0..EXIT_PORTAL_PATTERN.depth()).map(move |z| (x, y, z)))
            })
            .map(|(x, y, z)| found.get_block(x, y, z).pos())
            .collect();
        let mut changed = false;
        for pos in positions {
            let block = world.get_block_state(pos).get_block();
            if block == &vanilla_blocks::BEDROCK || block == &vanilla_blocks::END_PORTAL {
                changed |= world.set_block(
                    pos,
                    vanilla_blocks::END_STONE.default_state(),
                    UpdateFlags::UPDATE_ALL,
                );
            }
        }
        changed
    }

    /// Vanilla `resetSpikeCrystals`: pillar crystals lose their shields and beams.
    pub fn reset_spike_crystals(world: &World) {
        for spike in FeatureDecorationRunner::end_spikes_for_level(world.seed()) {
            for crystal in end_crystals_in(world, &spike_top_box(&spike)) {
                crystal.set_invulnerable(false);
                set_beam_target(&crystal, None);
            }
        }
    }

    /// Vanilla `DragonRespawnStage.tick`.
    fn tick_respawn_stage(
        &self,
        world: &Arc<World>,
        stage: DragonRespawnStage,
        crystals: &[SharedEntity],
        time: i32,
    ) {
        match stage {
            DragonRespawnStage::Start => {
                for crystal in crystals {
                    set_beam_target(crystal, Some(BEAM_TARGET));
                }
                self.set_respawn_stage(world, DragonRespawnStage::PreparingToSummonPillars);
            }
            DragonRespawnStage::PreparingToSummonPillars => {
                if time < PREPARING_DURATION {
                    if PREPARING_ROAR_TICKS.contains(&time) || time >= PREPARING_FINAL_ROAR {
                        world.level_event(
                            level_events::ANIMATION_DRAGON_SUMMON_ROAR,
                            BEAM_TARGET,
                            0,
                            None,
                        );
                    }
                } else {
                    self.set_respawn_stage(world, DragonRespawnStage::SummoningPillars);
                }
            }
            DragonRespawnStage::SummoningPillars => {
                self.tick_summoning_pillars(world, crystals, time);
            }
            DragonRespawnStage::SummoningDragon => {
                if time >= SUMMONING_DURATION {
                    self.set_respawn_stage(world, DragonRespawnStage::End);
                    Self::reset_spike_crystals(world);
                    for crystal in crystals {
                        set_beam_target(crystal, None);
                        let mut options = ExplosionOptions::new(
                            crystal.position(),
                            CRYSTAL_EXPLOSION_RADIUS,
                            ExplosionInteraction::None,
                        );
                        options.source = Some(Arc::clone(crystal));
                        world.explode(options);
                        crystal.set_removed(RemovalReason::Discarded);
                    }
                } else if time >= SUMMONING_ROAR_START {
                    world.level_event(
                        level_events::ANIMATION_DRAGON_SUMMON_ROAR,
                        BEAM_TARGET,
                        0,
                        None,
                    );
                } else if time == 0 {
                    for crystal in crystals {
                        set_beam_target(crystal, Some(BEAM_TARGET));
                    }
                } else if time < SUMMONING_EARLY_ROAR_END {
                    world.level_event(
                        level_events::ANIMATION_DRAGON_SUMMON_ROAR,
                        BEAM_TARGET,
                        0,
                        None,
                    );
                }
            }
            DragonRespawnStage::End => {}
        }
    }

    /// Vanilla `SUMMONING_PILLARS`: every 40 ticks a pillar is blasted and rebuilt.
    fn tick_summoning_pillars(&self, world: &Arc<World>, crystals: &[SharedEntity], time: i32) {
        let start_of_beam = time % PILLAR_INTERVAL == 0;
        let end_of_beam = time % PILLAR_INTERVAL == PILLAR_INTERVAL - 1;
        if !start_of_beam && !end_of_beam {
            return;
        }
        let spikes = FeatureDecorationRunner::end_spikes_for_level(world.seed());
        let index = (time / PILLAR_INTERVAL) as usize;
        let Some(spike) = spikes.get(index) else {
            if start_of_beam {
                self.set_respawn_stage(world, DragonRespawnStage::SummoningDragon);
            }
            return;
        };
        if start_of_beam {
            let top = BlockPos::new(spike.center_x, spike.height + 1, spike.center_z);
            for crystal in crystals {
                set_beam_target(crystal, Some(top));
            }
            return;
        }
        let min = BlockPos::new(
            spike.center_x - PILLAR_CLEAR_RADIUS,
            spike.height - PILLAR_CLEAR_RADIUS,
            spike.center_z - PILLAR_CLEAR_RADIUS,
        );
        let max = BlockPos::new(
            spike.center_x + PILLAR_CLEAR_RADIUS,
            spike.height + PILLAR_CLEAR_RADIUS,
            spike.center_z + PILLAR_CLEAR_RADIUS,
        );
        for pos in BlockPos::between_closed(min, max) {
            let _ = world.remove_block(pos, false);
        }
        world.explode(ExplosionOptions::new(
            DVec3::new(
                f64::from(spike.center_x as f32 + 0.5),
                f64::from(spike.height),
                f64::from(spike.center_z as f32 + 0.5),
            ),
            PILLAR_EXPLOSION_RADIUS,
            ExplosionInteraction::Block,
        ));
        let config = EndSpikeConfiguration {
            spikes: vec![spike.clone()],
            crystal_invulnerable: true,
            crystal_beam_target: Some(BEAM_TARGET.0),
        };
        let mut random = WorldgenRandom::from_seed(rand::random());
        let _ = FeatureDecorationRunner::place_end_spikes_in_world(
            world,
            &mut random,
            &config,
            BlockPos::new(spike.center_x, PILLAR_FEATURE_Y, spike.center_z),
        );
    }
}

#[cfg(test)]
mod tests;
