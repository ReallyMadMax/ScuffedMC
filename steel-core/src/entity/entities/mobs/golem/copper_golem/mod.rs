//! Vanilla `CopperGolem`: a golem built from a copper block that carries items from
//! copper chests to chests, oxidizes over time and finally turns into a statue.

mod ai;
mod state;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

pub use ai::CopperGolemAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
pub use state::CopperGolemState;
use state::OxidationLevel;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::CopperGolemEntityData;
use steel_registry::vanilla_game_rules::ENTITY_DROPS;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    level_events, sound_events, vanilla_attributes, vanilla_blocks, vanilla_game_events,
    vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, DowncastType, DowncastTypeKey,
};
use uuid::Uuid;

use crate::behavior::blocks::{ChestBlock, WeatherState};
use crate::behavior::{BLOCK_BEHAVIORS, InteractionResult};
use crate::block_entity::entities::CopperGolemStatueBlockEntity;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::behavior::BehaviorUtils;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::LightningBoltEntity;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    ContainerUser, DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, RemovalReason,
    SharedEntity, SpawnGroupData, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::inventory::lock::ContainerId;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

use super::GOLEM_AMBIENT_SOUND_INTERVAL;

/// Vanilla `IGNORE_WEATHERING_TICK`: the golem is waxed and never oxidizes.
const IGNORE_WEATHERING_TICK: i64 = -2;
/// Vanilla `UNSET_WEATHERING_TICK`: the next oxidation is scheduled on the next tick.
const UNSET_WEATHERING_TICK: i64 = -1;
/// Game ticks between two oxidation stages, inclusive range.
const WEATHERING_TICK_FROM: i64 = 504_000;
const WEATHERING_TICK_TO: i64 = 552_000;
/// The weathering tick a fully oxidized golem keeps.
const FULLY_OXIDIZED_WEATHERING_TICK: i64 = 0;
/// Per-tick chance that a fully oxidized golem standing in air turns into a statue.
const TURN_TO_STATUE_CHANCE: f32 = 0.0058;
/// Ticks before a fresh golem first looks for items to carry, inclusive-exclusive.
const SPAWN_COOLDOWN_MIN: i32 = 60;
const SPAWN_COOLDOWN_MAX: i32 = 100;
/// Vanilla `getContainerInteractionRange`.
const CONTAINER_INTERACTION_RANGE: f64 = 3.0;
/// Paths of at least this many blocks are always searched.
const REQUIRED_PATH_LENGTH: f32 = 48.0;
/// Pathfinding malus of fire and damaging blocks next to the path.
const HAZARD_IN_NEIGHBOR_MALUS: f32 = 16.0;
/// Fire itself is never walked through.
const FIRE_MALUS: f32 = -1.0;
/// Height the sheared antenna item drops from.
const SHEAR_DROP_HEIGHT: f64 = 1.5;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

static BRAIN_SENSORS: [SensorType<CopperGolemEntity>; 2] =
    [SensorType::nearest_living_entities(), SensorType::hurt_by()];
static BRAIN_PROVIDER: BrainProvider<CopperGolemEntity> =
    BrainProvider::new(&BRAIN_SENSORS, CopperGolemAi::activities);

/// State only the server keeps.
struct CopperGolemData {
    /// The chest the golem has open for its interaction, if any.
    opened_chest_pos: Option<BlockPos>,
    last_lightning_bolt_uuid: Option<Uuid>,
    /// The game time of the next oxidation, or one of the special weathering ticks.
    next_weathering_tick: i64,
}

/// A copper golem.
///
/// VANILLA CLIENT-LOCAL: the idle head spin and the container interaction animations
/// run on the client from the synced [`CopperGolemState`].
#[entity_behavior(class = "CopperGolem")]
pub struct CopperGolemEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<CopperGolemEntityData>,
    data: SyncMutex<CopperGolemData>,
}

// SAFETY: The owner-scoped type key uniquely identifies CopperGolemEntity.
unsafe impl DowncastType for CopperGolemEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/copper_golem");
}

impl CopperGolemEntity {
    /// The equipment slot holding the item on the golem's antenna.
    pub const EQUIPMENT_SLOT_ANTENNA: EquipmentSlot = EquipmentSlot::Saddle;

    /// Creates a copper golem.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved copper golem.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        let mut entity_data = CopperGolemEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let copper_golem = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            data: SyncMutex::new(CopperGolemData {
                opened_chest_pos: None,
                last_lightning_bolt_uuid: None,
                next_weathering_tick: UNSET_WEATHERING_TICK,
            }),
        };
        BRAIN_PROVIDER.make_brain(copper_golem.living_base.brain());
        let follow_range = copper_golem
            .attributes()
            .lock()
            .required_value(vanilla_attributes::FOLLOW_RANGE);
        {
            let mut navigation = copper_golem.mob_base.navigation().lock();
            navigation.set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
            navigation.set_can_open_doors(true);
        }
        copper_golem.set_persistence_required();
        copper_golem.set_state(CopperGolemState::Idle);
        {
            let mut malus = copper_golem.mob_base.pathfinding_malus().lock();
            malus.set(PathType::FireInNeighbor, HAZARD_IN_NEIGHBOR_MALUS);
            malus.set(PathType::DamagingInNeighbor, HAZARD_IN_NEIGHBOR_MALUS);
            malus.set(PathType::Fire, FIRE_MALUS);
        }
        copper_golem.living_base.brain().set_memory(
            &memory::TRANSPORT_ITEMS_COOLDOWN_TICKS,
            rand::random_range(SPAWN_COOLDOWN_MIN..SPAWN_COOLDOWN_MAX),
        );
        copper_golem
    }

    /// What the golem is doing with a container.
    #[must_use]
    pub fn state(&self) -> CopperGolemState {
        CopperGolemState::by_id(*self.entity_data.lock().copper_golem_state.get())
    }

    /// Sets what the golem is doing with a container.
    pub fn set_state(&self, state: CopperGolemState) {
        self.entity_data.lock().copper_golem_state.set(state.id());
    }

    /// How oxidized the golem is.
    #[must_use]
    pub fn weather_state(&self) -> WeatherState {
        WeatherState::by_id(*self.entity_data.lock().weather_state.get())
    }

    /// Sets how oxidized the golem is.
    pub fn set_weather_state(&self, state: WeatherState) {
        self.entity_data.lock().weather_state.set(state.id());
    }

    /// Scrapes one oxidation stage off, syncing the state even if it did not change.
    fn scrape_weather_state(&self) {
        let previous = self.weather_state().previous();
        self.entity_data
            .lock()
            .weather_state
            .set_and_force_dirty(previous.id(), true);
    }

    /// The game time of the next oxidation, or `-1` (unscheduled) or `-2` (waxed).
    #[must_use]
    pub fn next_weathering_tick(&self) -> i64 {
        self.data.lock().next_weathering_tick
    }

    fn set_next_weathering_tick(&self, tick: i64) {
        self.data.lock().next_weathering_tick = tick;
    }

    /// Records the chest the golem has opened.
    pub fn set_opened_chest_pos(&self, pos: BlockPos) {
        self.data.lock().opened_chest_pos = Some(pos);
    }

    /// Forgets the chest the golem had opened.
    pub fn clear_opened_chest_pos(&self) {
        self.data.lock().opened_chest_pos = None;
    }

    /// The chest the golem has opened.
    #[must_use]
    pub fn opened_chest_pos(&self) -> Option<BlockPos> {
        self.data.lock().opened_chest_pos
    }

    /// A golem just built from a copper block takes on that block's oxidation.
    pub fn spawn(&self, weather_state: WeatherState) {
        self.set_weather_state(weather_state);
        self.play_spawn_sound();
    }

    /// Plays the sound of a golem coming to life.
    pub fn play_spawn_sound(&self) {
        self.play_sound(
            &sound_events::ENTITY_COPPER_GOLEM_SPAWN,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    /// Whether the antenna holds an item shears take off (vanilla `readyForShearing`).
    #[must_use]
    pub fn ready_for_shearing(&self) -> bool {
        self.living_base
            .equipment()
            .lock()
            .get_ref(Self::EQUIPMENT_SLOT_ANTENNA)
            .item()
            .has_tag(&ItemTag::SHEARABLE_FROM_COPPER_GOLEM)
    }

    /// Takes the item off the antenna and drops it (vanilla `shear`).
    pub fn shear(&self, world: &World, sound_source: SoundSource) {
        world.play_sound_at(
            &sound_events::ENTITY_COPPER_GOLEM_SHEAR,
            sound_source,
            self.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        let antenna_item = self
            .living_base
            .equipment()
            .lock()
            .set(Self::EQUIPMENT_SLOT_ANTENNA, ItemStack::empty());
        let _ = self.spawn_at_location(antenna_item, SHEAR_DROP_HEIGHT);
    }

    /// Schedules and applies oxidation, and turns a fully oxidized golem into a statue.
    fn update_weathering(&self, world: &Arc<World>, game_time: i64) {
        let next_weathering_tick = self.next_weathering_tick();
        if next_weathering_tick == IGNORE_WEATHERING_TICK {
            return;
        }
        if next_weathering_tick == UNSET_WEATHERING_TICK {
            self.set_next_weathering_tick(
                game_time + rand::random_range(WEATHERING_TICK_FROM..=WEATHERING_TICK_TO),
            );
            return;
        }

        let weather_state = self.weather_state();
        let is_fully_oxidized = weather_state == WeatherState::Oxidized;
        if game_time >= next_weathering_tick && !is_fully_oxidized {
            let new_state = weather_state.next();
            self.set_weather_state(new_state);
            self.set_next_weathering_tick(if new_state == WeatherState::Oxidized {
                FULLY_OXIDIZED_WEATHERING_TICK
            } else {
                next_weathering_tick + rand::random_range(WEATHERING_TICK_FROM..=WEATHERING_TICK_TO)
            });
        }

        if is_fully_oxidized && self.can_turn_to_statue(world) {
            self.turn_to_statue(world);
        }
    }

    fn can_turn_to_statue(&self, world: &World) -> bool {
        world.get_block_state(self.block_position()).is_air()
            && rand::random::<f32>() <= TURN_TO_STATUE_CHANCE
    }

    fn turn_to_statue(&self, world: &Arc<World>) {
        let pos = self.block_position();
        let poses = BlockStateProperties::COPPER_GOLEM_POSE.possible_values;
        let pose = poses[rand::random_range(0..poses.len())];
        let statue = vanilla_blocks::OXIDIZED_COPPER_GOLEM_STATUE
            .default_state()
            .set_value(&BlockStateProperties::COPPER_GOLEM_POSE, pose)
            .set_value(
                &BlockStateProperties::HORIZONTAL_FACING,
                Direction::from_yaw(self.rotation().0),
            );
        world.set_block(pos, statue, UpdateFlags::UPDATE_ALL);
        let Some(block_entity) = world.get_block_entity(pos) else {
            return;
        };
        let Some(statue) = block_entity.downcast_ref::<CopperGolemStatueBlockEntity>() else {
            return;
        };
        statue.create_statue(self);
        self.drop_preserved_equipment();
        self.set_removed(RemovalReason::Discarded);
        self.play_sound(
            &sound_events::ENTITY_COPPER_GOLEM_BECOME_STATUE,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        if self.is_leashed() {
            if world.get_game_rule(&ENTITY_DROPS) {
                self.drop_leash();
            } else {
                self.remove_leash();
            }
        }
    }

    fn oxidation_level(&self) -> &'static OxidationLevel {
        OxidationLevel::of(self.weather_state())
    }

    /// Empties the golem's hand towards `player`.
    fn throw_held_item(&self, player: &Player) -> bool {
        let held = self
            .living_base
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::MainHand)
            .clone();
        if held.is_empty() {
            return false;
        }
        BehaviorUtils::throw_item(self, held, player.position());
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, ItemStack::empty());
        true
    }

    fn hurt_item_in_hand(player: &Player, hand: InteractionHand) {
        player.inventory.lock().hurt_item_in_hand(
            hand,
            1,
            player.has_infinite_materials() || player.arcane_flood(),
        );
    }
}

impl ContainerUser for CopperGolemEntity {
    fn has_container_open_for(&self, _container: ContainerId, pos: BlockPos) -> bool {
        let Some(opened_chest_pos) = self.opened_chest_pos() else {
            return false;
        };
        if opened_chest_pos == pos {
            return true;
        }
        let Some(world) = self.level() else {
            return false;
        };
        let state = world.get_block_state(opened_chest_pos);
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_chest_block()
            .is_some()
            && state.get_value(&BlockStateProperties::CHEST_TYPE) != ChestType::Single
            && ChestBlock::get_connected_block_pos(opened_chest_pos, state) == pos
    }

    fn container_interaction_range(&self) -> f64 {
        CONTAINER_INTERACTION_RANGE
    }
}

impl DefaultEntityPush for CopperGolemEntity {}

impl Entity for CopperGolemEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn is_hard_collision_relevant(&self) -> bool {
        false
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        // VANILLA CLIENT-LOCAL: the client sets up its animation states here.
        if let Some(world) = self.level() {
            self.update_weathering(&world, world.game_time());
        }
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    /// Vanilla `CopperGolem.thunderHit`: the default burn and damage, then one oxidation
    /// stage scraped off, once per bolt.
    fn thunder_hit(&self, world: &Arc<World>, lightning_bolt: &LightningBoltEntity) {
        self.default_thunder_hit(world, lightning_bolt);
        let lightning_bolt_uuid = lightning_bolt.uuid();
        {
            let mut data = self.data.lock();
            if data.last_lightning_bolt_uuid == Some(lightning_bolt_uuid) {
                return;
            }
            data.last_lightning_bolt_uuid = Some(lightning_bolt_uuid);
        }
        if self.weather_state() != WeatherState::Unaffected {
            self.set_next_weathering_tick(UNSET_WEATHERING_TICK);
            self.scrape_weather_state();
        }
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(self.oxidation_level().step_sound, SOUND_VOLUME, SOUND_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert("next_weather_age", self.next_weathering_tick());
        nbt.insert("weather_state", self.weather_state().serialized_name());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_next_weathering_tick(
            nbt.long("next_weather_age")
                .unwrap_or(UNSET_WEATHERING_TICK),
        );
        self.set_weather_state(
            nbt.string("weather_state")
                .and_then(|name| WeatherState::from_serialized_name(&name.to_str()))
                .unwrap_or(WeatherState::Unaffected),
        );
    }
}

impl LivingEntity for CopperGolemEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(self.oxidation_level().hurt_sound)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(self.oxidation_level().death_sound)
    }

    fn actually_hurt(&self, world: &World, source: &DamageSource, amount: f32) {
        self.default_actually_hurt(world, source, amount);
        self.set_state(CopperGolemState::Idle);
    }

    fn drop_equipment(&self) {
        self.drop_preserved_equipment();
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Mob::mob_ai_step(self, entity)
    }
}

impl Mob for CopperGolemEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        CopperGolemAi::update_activity(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        None
    }

    fn ambient_sound_interval(&self) -> i32 {
        GOLEM_AMBIENT_SOUND_INTERVAL
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.play_spawn_sound();
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = player.inventory.lock().get_item_in_hand(hand).clone();
        if item_stack.is_empty() && self.throw_held_item(player) {
            return InteractionResult::Success;
        }

        let Some(world) = self.level() else {
            return InteractionResult::Pass;
        };
        if item_stack.is(&vanilla_items::SHEARS) && self.ready_for_shearing() {
            self.shear(&world, SoundSource::Players);
            self.game_event_with_source_entity(&vanilla_game_events::SHEAR, Some(player));
            Self::hurt_item_in_hand(player, hand);
            return InteractionResult::Success;
        }

        let next_weathering_tick = self.next_weathering_tick();
        if item_stack.is(&vanilla_items::HONEYCOMB)
            && next_weathering_tick != IGNORE_WEATHERING_TICK
        {
            let pos = self.block_position();
            world.level_event(level_events::PARTICLES_WAX_ON, pos, 0, None);
            world.play_sound(
                &sound_events::ITEM_HONEYCOMB_WAX_ON,
                SoundSource::Blocks,
                pos,
                SOUND_VOLUME,
                SOUND_PITCH,
                None,
            );
            self.set_next_weathering_tick(IGNORE_WEATHERING_TICK);
            self.use_player_item(player, hand);
            return InteractionResult::SuccessServer;
        }

        if item_stack.item().has_tag(&ItemTag::AXES) {
            let scrape_wax = next_weathering_tick == IGNORE_WEATHERING_TICK;
            if scrape_wax || self.weather_state() != WeatherState::Unaffected {
                world.play_sound_at(
                    &sound_events::ITEM_AXE_SCRAPE,
                    self.sound_source(),
                    self.position(),
                    SOUND_VOLUME,
                    SOUND_PITCH,
                    None,
                );
                let particles = if scrape_wax {
                    level_events::PARTICLES_WAX_OFF
                } else {
                    level_events::PARTICLES_SCRAPE
                };
                world.level_event(particles, self.block_position(), 0, None);
                self.set_next_weathering_tick(UNSET_WEATHERING_TICK);
                if !scrape_wax {
                    self.scrape_weather_state();
                }
                Self::hurt_item_in_hand(player, hand);
                return InteractionResult::SuccessServer;
            }
        }

        InteractionResult::Pass
    }
}

impl PathfinderMob for CopperGolemEntity {}
