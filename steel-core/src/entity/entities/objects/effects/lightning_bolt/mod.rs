//! Vanilla `LightningBolt`: the short-lived entity a thunderstorm, `/summon` or a spawn
//! effect places, which sets fire, powers lightning rods, scrapes copper and strikes the
//! entities around it.
//!
//! VANILLA CLIENT-LOCAL: the thunder and impact sounds (`playLocalSound`), the sky flash
//! (`setSkyFlashTime`) and the bolt's render `seed` all live on clients, which run their own
//! copy of the bolt from `ClientboundAddEntity`.

use std::sync::{Arc, Weak};

use glam::DVec3;
use rand::{Rng, RngExt as _};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entity_data::LightningBoltEntityData;
use steel_registry::{level_events, vanilla_game_events};
use steel_utils::locks::SyncMutex;
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, WorldAabb};

use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::{FireBlock, WeatheringCopper};
use crate::behavior::waxables::get_normal_from_waxed_variant;
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySyncedData, RemovalReason, SharedEntity,
};
use crate::player::Player;
use crate::world::World;

/// Vanilla `START_LIFE`: the `life` a new bolt starts with; it strikes while `life` is this.
const START_LIFE: i32 = 2;
/// The `life` a bolt relights with for each further flash.
const FLASH_LIFE: i32 = 1;
/// Vanilla `random.nextInt(3) + 1`: after its strike, a bolt flashes again one to this
/// many times.
const MAX_FLASHES: i32 = 3;
/// Vanilla `random.nextInt(10)`: each dark tick, the next flash comes once `life` drops
/// below minus a roll under this bound.
const FLASH_DELAY_BOUND: i32 = 10;
/// Vanilla `DAMAGE_RADIUS`: how far around the bolt it strikes entities, in blocks.
const DAMAGE_RADIUS: f64 = 3.0;
/// Vanilla's unnamed `6.0`: the bolt's strike box reaches this much higher above its feet.
const STRIKE_BOX_HEIGHT: f64 = 6.0;
/// Fire sources the first strike adds around the bolt on Normal and Hard
/// (vanilla `spawnFire(4)`).
const STRIKE_EXTRA_FIRE_SOURCES: i32 = 4;
/// Each later flash only relights the bolt's own block (vanilla `spawnFire(0)`).
const FLASH_EXTRA_FIRE_SOURCES: i32 = 0;
/// Extra fire lands up to this many blocks off on each axis (vanilla `nextInt(3) - 1`).
const EXTRA_FIRE_REACH: i32 = 1;
/// Vanilla `1.0E-6`: the strike position sits this far below the bolt's feet, so a bolt
/// standing on a block's top face strikes that block.
const STRIKE_POSITION_EPSILON: f64 = 1.0e-6;
/// Vanilla `random.nextInt(3) + 3`: a strike starts this many copper-cleaning walks...
const MIN_CLEANING_WALKS: i32 = 3;
/// ...up to this many.
const MAX_CLEANING_WALKS: i32 = 5;
/// Vanilla `random.nextInt(8) + 1`: the longest cleaning walk, in steps.
const MAX_CLEANING_WALK_STEPS: i32 = 8;
/// Vanilla `BlockPos.randomInCube(random, 10, pos, 1)`: each step tries this many
/// random neighbors...
const CLEANING_STEP_CANDIDATES: i32 = 10;
/// ...up to this many blocks off on each axis.
const CLEANING_STEP_REACH: i32 = 1;
/// `ELECTRIC_SPARK` level-event data that sparks in every direction instead of along an
/// axis (vanilla `levelEvent(3002, pos, -1)`).
const SPARK_IN_ALL_DIRECTIONS: i32 = -1;

/// Server-side bolt state; vanilla saves none of it.
struct LightningBoltState {
    life: i32,
    flashes: i32,
    visual_only: bool,
    cause: Option<Weak<Player>>,
    hit_entities: Vec<SharedEntity>,
    blocks_set_on_fire: i32,
}

impl LightningBoltState {
    fn new() -> Self {
        Self {
            life: START_LIFE,
            flashes: rand::random_range(1..=MAX_FLASHES),
            visual_only: false,
            cause: None,
            hit_entities: Vec::new(),
            blocks_set_on_fire: 0,
        }
    }
}

/// Vanilla `LightningBolt`.
#[entity_behavior(class = "LightningBolt")]
pub struct LightningBoltEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<LightningBoltEntityData>,
    state: SyncMutex<LightningBoltState>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `LightningBoltEntity`.
unsafe impl DowncastType for LightningBoltEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/lightning_bolt");
}

impl LightningBoltEntity {
    /// Creates a bolt that strikes on its first tick.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a bolt from saved data. Vanilla never saves bolts (`noSave`), but the
    /// shared entity loader still needs the constructor.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(LightningBoltEntityData::new()),
            state: SyncMutex::new(LightningBoltState::new()),
        }
    }

    /// Sets whether this bolt only flashes: a visual-only bolt sets no fire and strikes no
    /// entities, but still powers rods, scrapes copper and emits its game event.
    pub fn set_visual_only(&self, visual_only: bool) {
        self.state.lock().visual_only = visual_only;
    }

    /// Whether this bolt only flashes.
    #[must_use]
    pub fn is_visual_only(&self) -> bool {
        self.state.lock().visual_only
    }

    /// The player who called this bolt down, if it is still online.
    #[must_use]
    pub fn cause(&self) -> Option<Arc<Player>> {
        self.state.lock().cause.as_ref().and_then(Weak::upgrade)
    }

    /// Sets the player who called this bolt down.
    pub fn set_cause(&self, cause: Option<&Arc<Player>>) {
        self.state.lock().cause = cause.map(Arc::downgrade);
    }

    /// How many fire blocks this bolt has placed.
    #[must_use]
    pub fn blocks_set_on_fire(&self) -> i32 {
        self.state.lock().blocks_set_on_fire
    }

    /// The still-alive entities this bolt has struck.
    #[must_use]
    pub fn hit_entities(&self) -> Vec<SharedEntity> {
        self.state
            .lock()
            .hit_entities
            .iter()
            .filter(|entity| entity.is_alive())
            .cloned()
            .collect()
    }

    /// The block below the bolt's feet: the block it struck.
    fn strike_position(&self) -> BlockPos {
        let position = self.position();
        BlockPos::containing(position.x, position.y - STRIKE_POSITION_EPSILON, position.z)
    }

    fn power_lightning_rod(&self, world: &Arc<World>) {
        let strike_position = self.strike_position();
        let state_below = world.get_block_state(strike_position);
        if let Some(lightning_rod) = BLOCK_BEHAVIORS
            .get_behavior(state_below.get_block())
            .as_lightning_rod_block()
        {
            lightning_rod.on_lightning_strike(state_below, world, strike_position);
        }
    }

    /// Lights the bolt's block and `additional_sources` random blocks around it, where fire
    /// may spread and survive.
    fn spawn_fire(&self, world: &Arc<World>, additional_sources: i32) {
        if self.is_visual_only() {
            return;
        }
        let pos = self.block_position();
        if !world.can_spread_fire_around(pos) {
            return;
        }
        self.try_set_on_fire(world, pos);
        let mut random = rand::rng();
        for _ in 0..additional_sources {
            let nearby_pos = pos.offset(
                random.random_range(-EXTRA_FIRE_REACH..=EXTRA_FIRE_REACH),
                random.random_range(-EXTRA_FIRE_REACH..=EXTRA_FIRE_REACH),
                random.random_range(-EXTRA_FIRE_REACH..=EXTRA_FIRE_REACH),
            );
            self.try_set_on_fire(world, nearby_pos);
        }
    }

    fn try_set_on_fire(&self, world: &Arc<World>, pos: BlockPos) {
        let fire = FireBlock::get_state(world.as_ref(), pos);
        if world.get_block_state(pos).is_air()
            && BLOCK_BEHAVIORS
                .get_behavior(fire.get_block())
                .can_survive(fire, world.as_ref(), pos)
        {
            world.set_block(pos, fire, UpdateFlags::UPDATE_ALL);
            self.state.lock().blocks_set_on_fire += 1;
        }
    }

    /// Scrapes struck weathering copper bare, then lets random walks from it scrape one
    /// stage off the weathering copper they step on. Waxed copper is not scraped, but
    /// still starts the walks.
    pub(crate) fn clear_copper_on_lightning_strike(
        world: &Arc<World>,
        struck_pos: BlockPos,
        random: &mut dyn Rng,
    ) {
        let struck_block = world.get_block_state(struck_pos).get_block();
        let is_waxed = get_normal_from_waxed_variant(struck_block).is_some();
        let is_weathering_copper = WeatheringCopper::is_weathering_copper(struck_block);
        if !is_weathering_copper && !is_waxed {
            return;
        }
        if is_weathering_copper {
            world.set_block(
                struck_pos,
                WeatheringCopper::get_first(world.get_block_state(struck_pos)),
                UpdateFlags::UPDATE_ALL,
            );
        }
        let walks = random.random_range(MIN_CLEANING_WALKS..=MAX_CLEANING_WALKS);
        for _ in 0..walks {
            let steps = random.random_range(1..=MAX_CLEANING_WALK_STEPS);
            Self::random_walk_cleaning_copper(world, struck_pos, steps, random);
        }
    }

    fn random_walk_cleaning_copper(
        world: &Arc<World>,
        original_strike_pos: BlockPos,
        step_count: i32,
        random: &mut dyn Rng,
    ) {
        let mut work_pos = original_strike_pos;
        for _ in 0..step_count {
            let Some(step_pos) = Self::random_step_cleaning_copper(world, work_pos, random) else {
                break;
            };
            work_pos = step_pos;
        }
    }

    /// Scrapes the first weathering copper among random neighbors of `pos` and steps onto
    /// it; unaffected copper still takes the step.
    fn random_step_cleaning_copper(
        world: &Arc<World>,
        pos: BlockPos,
        random: &mut dyn Rng,
    ) -> Option<BlockPos> {
        for _ in 0..CLEANING_STEP_CANDIDATES {
            let candidate = pos.offset(
                random.random_range(-CLEANING_STEP_REACH..=CLEANING_STEP_REACH),
                random.random_range(-CLEANING_STEP_REACH..=CLEANING_STEP_REACH),
                random.random_range(-CLEANING_STEP_REACH..=CLEANING_STEP_REACH),
            );
            let state = world.get_block_state(candidate);
            if WeatheringCopper::is_weathering_copper(state.get_block()) {
                if let Some(previous) = WeatheringCopper::get_previous(state) {
                    world.set_block(candidate, previous, UpdateFlags::UPDATE_ALL);
                }
                world.level_event(
                    level_events::PARTICLES_ELECTRIC_SPARK,
                    candidate,
                    SPARK_IN_ALL_DIRECTIONS,
                    None,
                );
                return Some(candidate);
            }
        }
        None
    }

    fn tick_server(&self, world: &Arc<World>) {
        if self.state.lock().life == START_LIFE {
            if matches!(world.difficulty(), Difficulty::Normal | Difficulty::Hard) {
                self.spawn_fire(world, STRIKE_EXTRA_FIRE_SOURCES);
            }
            self.power_lightning_rod(world);
            Self::clear_copper_on_lightning_strike(world, self.strike_position(), &mut rand::rng());
            self.game_event(&vanilla_game_events::LIGHTNING_STRIKE);
        }

        let life = {
            let mut state = self.state.lock();
            state.life -= 1;
            state.life
        };
        if life < 0 {
            let flashes = self.state.lock().flashes;
            if flashes == 0 {
                // TODO: Trigger `CriteriaTriggers.LIGHTNING_STRIKE` for every player closer
                // than 256 blocks, with the alive entities not in `hit_entities` inside the
                // box reaching vanilla's `DETECTION_RADIUS` (15 blocks) around the bolt and
                // `STRIKE_BOX_HEIGHT` higher, once advancement criteria exist.
                self.set_removed(RemovalReason::Discarded);
            } else if life < -rand::random_range(0..FLASH_DELAY_BOUND) {
                {
                    let mut state = self.state.lock();
                    state.flashes -= 1;
                    state.life = FLASH_LIFE;
                }
                self.spawn_fire(world, FLASH_EXTRA_FIRE_SOURCES);
            }
        }

        if self.state.lock().life >= 0 && !self.is_visual_only() {
            self.strike_entities(world);
        }
    }

    /// Strikes every alive entity in the bolt's strike box.
    fn strike_entities(&self, world: &Arc<World>) {
        let position = self.position();
        let strike_box = WorldAabb::new(
            position.x - DAMAGE_RADIUS,
            position.y - DAMAGE_RADIUS,
            position.z - DAMAGE_RADIUS,
            position.x + DAMAGE_RADIUS,
            position.y + STRIKE_BOX_HEIGHT + DAMAGE_RADIUS,
            position.z + DAMAGE_RADIUS,
        );
        let entities = world.get_entities_in_aabb_excluding(&strike_box, self, Entity::is_alive);
        for entity in &entities {
            entity.thunder_hit(world, self);
        }
        let mut state = self.state.lock();
        for entity in entities {
            if !state
                .hit_entities
                .iter()
                .any(|hit| hit.is_same_entity(entity.as_ref()))
            {
                state.hit_entities.push(entity);
            }
        }
        // TODO: Trigger `CriteriaTriggers.CHANNELED_LIGHTNING` for `cause` with this tick's
        // struck entities once advancement criteria exist.
    }
}

impl Entity for LightningBoltEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.default_tick();
        if let Some(world) = self.level() {
            self.tick_server(&world);
        }
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Weather
    }

    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }
}

#[cfg(test)]
mod tests;
