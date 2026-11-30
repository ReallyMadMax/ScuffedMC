//! Vanilla `Sniffer`: an ancient animal that sniffs out spots of diggable ground and
//! digs up seeds there.
//!
//! Its brain walks through the synced [`SnifferState`]s: it sniffs, searches its way
//! to a scented spot, digs, rises and feels happy. Breeding drops a sniffer egg
//! item instead of spawning a child.

mod ai;
mod behaviors;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

pub use ai::SnifferAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::SnifferState;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::SnifferEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt, sound_events, vanilla_entities, vanilla_game_events, vanilla_items,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, GlobalPos,
};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory::{self, GlobalPosList, MemoryKey};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::goal::random_pos::land_random_pos;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntityEventSource as _, EntityPose, EntitySpawnReason, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData,
    next_entity_id, sync_dirty_mob_effects,
};
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::game_event::GameEventContext;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `Sniffer.SNIFFER_BABY_START_AGE`, in ticks.
const SNIFFER_BABY_START_AGE: i32 = -48_000;
/// Vanilla `Sniffer.DIGGING_BB_HEIGHT_OFFSET`: digging lowers the box by this much.
const DIGGING_BB_HEIGHT_OFFSET: f32 = 0.4;
const DIGGING_EYE_HEIGHT: f32 = 0.81;
const MAX_HEAD_Y_ROT: f32 = 50.0;
/// Pathfinding malus for the path types sniffers avoid.
const AVOIDED_MALUS: f32 = -1.0;
/// Pathfinding malus for water while burning or swimming.
const ALLOWED_MALUS: f32 = 0.0;
/// Below this squared horizontal speed, a jump gets a forward nudge.
const JUMP_NUDGE_MAX_SPEED_SQR: f64 = 0.01;
const JUMP_NUDGE_SPEED: f32 = 0.1;
const EGG_PLOP_BASE_PITCH: f32 = 0.5;
const EGG_PLOP_PITCH_SPREAD: f32 = 0.2;
/// Volume and pitch of the sniffer's sounds unless noted otherwise.
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const STEP_VOLUME: f32 = 0.15;
const EAT_MIN_PITCH: f32 = 0.8;
const EAT_MAX_PITCH: f32 = 1.2;
const BABY_SCENTING_PITCH: f32 = 1.3;
/// Vanilla `Sniffer.DIGGING_DROP_SEED_OFFSET_TICKS`: the seed drops this long after
/// digging starts.
const DIGGING_DROP_SEED_OFFSET_TICKS: i32 = 120;
/// Ticks between the game events a digging sniffer emits.
const DIGGING_GAME_EVENT_INTERVAL: i32 = 10;
/// How far ahead of the body the head reaches, in blocks.
const HEAD_FORWARD_DISTANCE: f64 = 2.25;
/// The head block is looked up this far above the feet.
const HEAD_BLOCK_Y_OFFSET: f32 = 0.2;
/// Vanilla `getOnPos()`'s offset below the feet.
const ON_POS_OFFSET: f32 = 1.0e-5;
/// Rings of random spots tried while looking for a dig spot.
const DIG_POSITION_ATTEMPTS: i32 = 5;
const DIG_POSITION_MIN_HORIZONTAL_DIST: i32 = 10;
const DIG_POSITION_HORIZONTAL_DIST_STEP: i32 = 2;
const DIG_POSITION_VERTICAL_DIST: i32 = 3;
const DIG_PATH_REACH_RANGE: i32 = 1;
/// Explored positions kept when the newest one is added.
const MAX_EXPLORED_POSITIONS_KEPT: usize = 20;

static BRAIN_MEMORIES: [MemoryKey; 1] = [memory::SNIFFER_EXPLORED_POSITIONS.key()];
static BRAIN_SENSORS: [SensorType<SnifferEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::nearest_players(),
    SensorType::food_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<SnifferEntity> =
    BrainProvider::with_memories(&BRAIN_MEMORIES, &BRAIN_SENSORS, SnifferAi::activities);

/// A sniffer entity.
#[entity_behavior(class = "Sniffer")]
pub struct SnifferEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<SnifferEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SnifferEntity.
unsafe impl DowncastType for SnifferEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/sniffer");
}

impl SnifferEntity {
    /// Creates a new sniffer.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved sniffer.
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
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        mob_base.navigation().lock().set_can_float(true);
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::Water, AVOIDED_MALUS);
            malus.set(PathType::OnTopOfPowderSnow, AVOIDED_MALUS);
            malus.set(PathType::DamageCautious, AVOIDED_MALUS);
        }
        let mut entity_data = SnifferEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let sniffer = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(sniffer.living_base.brain());
        sniffer
    }

    /// Whether `item_stack` is sniffer food: it tempts sniffers and breeds them.
    #[must_use]
    pub fn is_sniffer_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::SNIFFER_FOOD)
    }

    /// The vanilla `DIGGING_DIMENSIONS`: the default box lowered while digging.
    fn digging_dimensions(&self) -> EntityDimensions {
        let dimensions = self.entity_type.dimensions;
        EntityDimensions::new(
            dimensions.width,
            dimensions.height - DIGGING_BB_HEIGHT_OFFSET,
            DIGGING_EYE_HEIGHT,
        )
    }

    /// What the sniffer is doing.
    #[must_use]
    pub fn state(&self) -> SnifferState {
        *self.entity_data.lock().state.get()
    }

    /// Sets the synced state; a change refreshes the dimensions, which depend on it.
    fn set_state(&self, state: SnifferState) {
        let changed = {
            let mut entity_data = self.entity_data.lock();
            let changed = *entity_data.state.get() != state;
            entity_data.state.set(state);
            changed
        };
        if changed {
            self.refresh_dimensions();
        }
    }

    /// Whether the sniffer is walking to a scented spot.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.state() == SnifferState::Searching
    }

    /// Whether a player holding sniffer food tempts it.
    #[must_use]
    pub fn is_tempted(&self) -> bool {
        self.living_base
            .brain()
            .has_memory_value(&memory::TEMPTING_PLAYER)
    }

    /// Whether the sniffer is free to sniff: calm, unled, standing on dry ground.
    #[must_use]
    pub fn can_sniff(&self) -> bool {
        !self.is_tempted()
            && !self.is_panicking()
            && !self.is_in_water()
            && !self.is_in_love()
            && self.on_ground()
            && !self.is_passenger()
            && !self.is_leashed()
    }

    /// Whether the client plays the digging sound loop (vanilla `canPlayDiggingSound`).
    #[must_use]
    pub fn can_play_digging_sound(&self) -> bool {
        matches!(
            self.state(),
            SnifferState::Digging | SnifferState::Searching
        )
    }

    /// The block the head is over, slightly above the feet.
    fn head_block(&self) -> BlockPos {
        let head = self.head_position();
        BlockPos::containing(
            head.x,
            self.position().y + f64::from(HEAD_BLOCK_Y_OFFSET),
            head.z,
        )
    }

    fn head_position(&self) -> DVec3 {
        self.position() + self.forward() * HEAD_FORWARD_DISTANCE
    }

    /// Moves to `state`, playing its sound and starting its side effects.
    fn transition_to(&self, state: SnifferState) {
        match state {
            SnifferState::Idling | SnifferState::Searching => self.set_state(state),
            SnifferState::FeelingHappy => {
                self.play_sound(
                    &sound_events::ENTITY_SNIFFER_HAPPY,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
                self.set_state(state);
            }
            SnifferState::Scenting => {
                self.set_state(state);
                self.on_scenting_start();
            }
            SnifferState::Sniffing => {
                self.play_sound(
                    &sound_events::ENTITY_SNIFFER_SNIFFING,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
                self.set_state(state);
            }
            SnifferState::Digging => {
                self.set_state(state);
                self.on_digging_start();
            }
            SnifferState::Rising => {
                self.play_sound(
                    &sound_events::ENTITY_SNIFFER_DIGGING_STOP,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
                self.set_state(state);
            }
        }
    }

    fn on_scenting_start(&self) {
        let pitch = if AgeableMob::is_baby(self) {
            BABY_SCENTING_PITCH
        } else {
            SOUND_PITCH
        };
        self.play_sound(&sound_events::ENTITY_SNIFFER_SCENTING, SOUND_VOLUME, pitch);
    }

    fn on_digging_start(&self) {
        self.entity_data
            .lock()
            .drop_seed_at_tick
            .set(self.tick_count() + DIGGING_DROP_SEED_OFFSET_TICKS);
        self.broadcast_entity_event(EntityStatus::SnifferDiggingSound);
    }

    /// Remembers the ground the sniffer stands on as dug once a dig succeeded.
    fn on_digging_complete(&self, success: bool) {
        if success && let Some(on_pos) = self.on_pos(ON_POS_OFFSET) {
            self.store_explored_position(on_pos);
        }
    }

    /// A random reachable spot of unexplored diggable ground nearby, trying ever
    /// farther rings.
    fn calculate_dig_position(&self) -> Option<BlockPos> {
        let world = self.level()?;
        let border = world.world_border_snapshot();
        (0..DIG_POSITION_ATTEMPTS)
            .filter_map(|attempt| {
                land_random_pos(
                    self,
                    DIG_POSITION_MIN_HORIZONTAL_DIST + DIG_POSITION_HORIZONTAL_DIST_STEP * attempt,
                    DIG_POSITION_VERTICAL_DIST,
                )
            })
            .map(|position| BlockPos::containing(position.x, position.y, position.z))
            .filter(|pos| border.is_block_within_bounds(*pos))
            .map(|pos| pos.below())
            .find(|pos| self.can_dig_at(&world, *pos))
    }

    /// Whether the sniffer may dig the ground in front of its head now.
    fn can_dig(&self) -> bool {
        if self.is_panicking()
            || self.is_tempted()
            || AgeableMob::is_baby(self)
            || self.is_in_water()
            || !self.on_ground()
            || self.is_passenger()
        {
            return false;
        }
        self.level()
            .is_some_and(|world| self.can_dig_at(&world, self.head_block().below()))
    }

    /// Whether `pos` is unexplored diggable ground the sniffer can walk up to
    /// (vanilla's `canDig(BlockPos)` overload).
    fn can_dig_at(&self, world: &Arc<World>, pos: BlockPos) -> bool {
        world
            .get_block_state(pos)
            .get_block()
            .has_tag(&BlockTag::SNIFFER_DIGGABLE_BLOCK)
            && !self
                .explored_positions()
                .iter()
                .any(|explored| explored.dimension == world.key && explored.pos == pos)
            && self
                .create_path_to(pos, DIG_PATH_REACH_RANGE)
                .is_some_and(|path| path.can_reach())
    }

    /// Drops a roll of the digging loot table at the head block once digging has
    /// gone on long enough.
    fn drop_seed(&self) {
        let drop_seed_at_tick = *self.entity_data.lock().drop_seed_at_tick.get();
        if drop_seed_at_tick != self.tick_count() {
            return;
        }

        let head = self.head_block();
        let position = DVec3::new(
            f64::from(head.x()),
            f64::from(head.y()),
            f64::from(head.z()),
        );
        self.drop_from_gift_loot_table(
            &vanilla_loot_tables::GAMEPLAY_SNIFFER_DIGGING,
            &mut |world, item_stack| {
                let item = ItemEntity::with_item(
                    &vanilla_entities::ITEM,
                    next_entity_id(),
                    position,
                    item_stack,
                    Arc::downgrade(world),
                );
                item.set_default_pickup_delay();
                if let Err(error) = world.try_add_entity(Arc::new(item)) {
                    log::debug!("failed to add a dug up item: {error}");
                }
            },
        );
        self.play_sound(
            &sound_events::ENTITY_SNIFFER_DROP_SEED,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    /// Emits the digging game event every few ticks.
    fn emit_digging_particles(&self) {
        // VANILLA CLIENT-LOCAL: the block particles and hit sounds of
        // `Sniffer.emitDiggingParticles` only play on the client.
        if self.tick_count() % DIGGING_GAME_EVENT_INTERVAL != 0 {
            return;
        }
        if let Some(world) = self.level() {
            world.game_event(
                &vanilla_game_events::ENTITY_ACTION,
                self.head_block(),
                &GameEventContext::new(Some(self.as_entity_event_source()), None),
            );
        }
    }

    /// Remembers `pos` in the sniffer's dimension as dug, keeping the newest
    /// positions.
    fn store_explored_position(&self, pos: BlockPos) {
        let Some(world) = self.level() else {
            return;
        };
        let mut updated: Vec<GlobalPos> = self
            .explored_positions()
            .into_iter()
            .take(MAX_EXPLORED_POSITIONS_KEPT)
            .collect();
        updated.insert(0, GlobalPos::new(world.key.clone(), pos));
        self.living_base.brain().set_memory(
            &memory::SNIFFER_EXPLORED_POSITIONS,
            GlobalPosList::new(updated),
        );
    }

    /// The dimension-qualified spots the sniffer has dug, newest first.
    #[must_use]
    pub fn explored_positions(&self) -> Vec<GlobalPos> {
        self.living_base
            .brain()
            .get_memory(&memory::SNIFFER_EXPLORED_POSITIONS)
            .map_or_else(Vec::new, GlobalPosList::into_vec)
    }
}

impl DefaultEntityPush for SnifferEntity {}

impl Entity for SnifferEntity {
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
        // VANILLA CLIENT-LOCAL: `Sniffer.playSearchingSound` only plays while searching
        // on the client.
        if self.state() == SnifferState::Digging {
            self.emit_digging_particles();
            self.drop_seed();
        }
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = if self.state() == SnifferState::Digging {
            self.digging_dimensions()
        } else {
            self.entity_type.dimensions
        };
        dimensions
            .scale(LivingEntity::get_age_scale(self))
            .scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_SNIFFER_STEP, STEP_VOLUME, SOUND_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
    }
}

impl LivingEntity for SnifferEntity {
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
        Some(&sound_events::ENTITY_SNIFFER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SNIFFER_DEATH)
    }

    fn die(&self, source: &DamageSource) {
        self.transition_to(SnifferState::Idling);
        self.default_die(source);
    }

    /// Nudges a jump that barely moves forward.
    fn jump_from_ground(&self) {
        self.default_jump_from_ground();
        let speed_modifier = self
            .mob_base
            .controls()
            .lock()
            .move_control
            .speed_modifier();
        if speed_modifier <= 0.0 {
            return;
        }
        let velocity = self.velocity();
        if velocity.x * velocity.x + velocity.z * velocity.z < JUMP_NUDGE_MAX_SPEED_SQR {
            self.move_relative(JUMP_NUDGE_SPEED, DVec3::Z);
        }
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for SnifferEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }

    fn get_baby_start_age(&self) -> i32 {
        SNIFFER_BABY_START_AGE
    }
}

impl Animal for SnifferEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_sniffer_food(item_stack)
    }

    /// Sniffers only mate with sniffers that are idling, scenting or happy.
    fn can_mate(&self, partner: &dyn Animal) -> bool {
        let Some(partner_sniffer) = partner.downcast_ref::<Self>() else {
            return false;
        };
        let can_mate_in = |state: SnifferState| {
            matches!(
                state,
                SnifferState::Idling | SnifferState::Scenting | SnifferState::FeelingHappy
            )
        };
        can_mate_in(self.state())
            && can_mate_in(partner_sniffer.state())
            && self.uuid() != partner.uuid()
            && self.is_in_love()
            && partner.is_in_love()
    }

    /// Breeding drops a sniffer egg instead of spawning a child.
    fn spawn_child_from_breeding(&self, world: &Arc<World>, partner: &dyn Animal) {
        let egg = ItemEntity::with_item(
            &vanilla_entities::ITEM,
            next_entity_id(),
            self.position(),
            ItemStack::new(&vanilla_items::SNIFFER_EGG),
            Arc::downgrade(world),
        );
        egg.set_default_pickup_delay();
        self.finalize_spawn_child_from_breeding(world, partner, None);
        let pitch = (rand::random::<f32>() - rand::random::<f32>()) * EGG_PLOP_PITCH_SPREAD
            + EGG_PLOP_BASE_PITCH;
        self.play_sound(&sound_events::BLOCK_SNIFFER_EGG_PLOP, SOUND_VOLUME, pitch);
        if let Err(error) = world.try_add_entity(Arc::new(egg)) {
            log::error!("failed to add a sniffer egg laid by {}: {error}", self.id());
        }
    }

    fn play_eating_sound(&self) {
        if let Some(world) = self.level() {
            let pitch = rand::random::<f32>() * (EAT_MAX_PITCH - EAT_MIN_PITCH) + EAT_MIN_PITCH;
            world.play_sound_at(
                &sound_events::ENTITY_SNIFFER_EAT,
                SoundSource::Neutral,
                self.position(),
                SOUND_VOLUME,
                pitch,
                None,
            );
        }
    }
}

impl Mob for SnifferEntity {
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
        SnifferAi::update_activity(self);
        Animal::custom_server_ai_step_animal(self);
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_Y_ROT
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        (!matches!(
            self.state(),
            SnifferState::Digging | SnifferState::Searching
        ))
        .then_some(&sound_events::ENTITY_SNIFFER_IDLE)
    }

    /// Water stops being avoided while the sniffer is burning or already in it.
    fn on_pathfinding_start(&self) {
        if self.is_on_fire() || self.is_in_water() {
            self.set_pathfinding_malus(PathType::Water, ALLOWED_MALUS);
        }
    }

    fn on_pathfinding_done(&self) {
        self.set_pathfinding_malus(PathType::Water, AVOIDED_MALUS);
    }

    /// Vanilla's matching `getQuadLeashOffsets` only places the rendered ropes.
    fn mob_support_quad_leash(&self) -> bool {
        true
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Feeding plays the eating sound a second time on top of `Animal`'s, as vanilla
    /// does.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let is_food = {
            let inventory = player.inventory.lock();
            self.is_food(inventory.get_item_in_hand(hand))
        };
        let result = Animal::mob_interact_animal(self, player, hand);
        if result.consumes_action() && is_food {
            self.play_eating_sound();
        }
        result
    }
}

impl PathfinderMob for SnifferEntity {}
