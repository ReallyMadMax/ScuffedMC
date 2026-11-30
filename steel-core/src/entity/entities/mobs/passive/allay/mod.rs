//! Vanilla `Allay`: a flying helper that holds an item it is given, collects matching
//! items and brings them to the player or note block it likes. It dances near a playing
//! jukebox, when an amethyst shard duplicates it.

mod ai;
mod listeners;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::POTION_CONTENTS;
use steel_registry::enchantment_effect::EnchantmentEffectComponent;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::AllayEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_blocks,
    vanilla_entities, vanilla_game_events, vanilla_game_rules,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

pub use ai::AllayAi;
use listeners::{AllayJukeboxListener, AllayVibrations};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::behavior::BehaviorUtils;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::FlyingMoveControl;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntitySyncedData, InventoryCarrier,
    LivingEntity, LivingEntityBase, LivingEntitySyncedData, Mob, MobBase, MoveResult,
    PathfinderMob, SharedEntity, next_entity_id, sync_dirty_mob_effects,
};
use crate::inventory::container::{Container as _, SimpleContainer};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::game_event::DynamicGameEventListener;
use crate::world::game_event::vibrations::{
    VibrationData, VibrationListener, VibrationSystem, ticker,
};
use crate::world::{LevelReader as _, World};

/// Vanilla `ITEM_PICKUP_REACH`: items are picked up this far around its box.
const ITEM_PICKUP_REACH: DVec3 = DVec3::new(1.0, 1.0, 1.0);
/// Vanilla `DUPLICATION_COOLDOWN_TICKS`: ticks after duplicating before it can again.
pub const DUPLICATION_COOLDOWN_TICKS: i64 = 6000;
/// Vanilla `DEFAULT_DUPLICATION_COOLDOWN`.
const DEFAULT_DUPLICATION_COOLDOWN: i64 = 0;
/// Vanilla `MAX_NOTEBLOCK_DISTANCE`: a liked note block counts this far away, in blocks.
pub const MAX_NOTEBLOCK_DISTANCE: i32 = 1024;
/// It heals [`HEAL_AMOUNT`] every this many ticks.
const HEAL_INTERVAL: i32 = 10;
const HEAL_AMOUNT: f32 = 1.0;
/// A dancing allay checks whether its jukebox still plays every this many ticks.
const STOP_DANCING_CHECK_INTERVAL: i32 = 20;
/// Vanilla `FlyingMoveControl(this, 20, true)`.
const MAX_TURN: i32 = 20;
const HOVERS_IN_PLACE: bool = true;
/// Vanilla `FlyingPathNavigation.setRequiredPathLength(48.0F)`.
const REQUIRED_PATH_LENGTH: f32 = 48.0;
const SOUND_VOLUME: f32 = 0.4;
/// Interaction sounds play at vanilla's `2.0F` volume and `1.0F` pitch.
const INTERACTION_SOUND_VOLUME: f32 = 2.0;
const INTERACTION_SOUND_PITCH: f32 = 1.0;
const TAG_LISTENER: &str = VibrationData::NBT_TAG_KEY;
const TAG_DUPLICATION_COOLDOWN: &str = "DuplicationCooldown";

static BRAIN_MEMORIES: [MemoryKey; 3] = [
    memory::LIKED_PLAYER.key(),
    memory::LIKED_NOTEBLOCK_POSITION.key(),
    memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS.key(),
];
static BRAIN_SENSORS: [SensorType<AllayEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::hurt_by(),
    SensorType::nearest_items(),
];
static BRAIN_PROVIDER: BrainProvider<AllayEntity> =
    BrainProvider::with_memories(&BRAIN_MEMORIES, &BRAIN_SENSORS, AllayAi::activities);

/// Server-side state that is not synced.
struct AllayState {
    jukebox_pos: Option<BlockPos>,
    duplication_cooldown: i64,
}

/// An allay.
#[entity_behavior(class = "Allay")]
pub struct AllayEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<AllayEntityData>,
    inventory: SyncMutex<SimpleContainer>,
    state: SyncMutex<AllayState>,
    vibrations: Arc<AllayVibrations>,
    dynamic_vibration_listener: DynamicGameEventListener,
    dynamic_jukebox_listener: DynamicGameEventListener,
    move_control: FlyingMoveControl,
}

// SAFETY: The owner-scoped type key uniquely identifies AllayEntity.
unsafe impl DowncastType for AllayEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/allay");
}

impl AllayEntity {
    /// Creates a new allay.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, Weak::clone(&world)),
            entity_type,
            world,
        )
    }

    /// Loads a saved allay.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        let world = Weak::clone(&load.world);
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            world,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef, world: Weak<World>) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        {
            let follow_range = living_base
                .attributes()
                .lock()
                .required_value(vanilla_attributes::FOLLOW_RANGE);
            let mut navigation = mob_base.navigation().lock();
            navigation.set_navigation_type(NavigationType::Flying);
            navigation.set_can_open_doors(false);
            navigation.set_can_float(true);
            navigation.set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
        }
        let mut entity_data = AllayEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let id = base.id();
        let eye_height = entity_type.dimensions.eye_height;
        let vibrations = Arc::new(AllayVibrations::new(id, eye_height));
        let system: Weak<dyn VibrationSystem> = Arc::downgrade(&vibrations) as Weak<_>;
        let vibration_listener = Arc::new(VibrationListener::new(system, Weak::clone(&world)));
        let jukebox_listener = Arc::new(AllayJukeboxListener::new(id, eye_height, world));

        let allay = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            inventory: SyncMutex::new(SimpleContainer::new(1)),
            state: SyncMutex::new(AllayState {
                jukebox_pos: None,
                duplication_cooldown: DEFAULT_DUPLICATION_COOLDOWN,
            }),
            vibrations,
            dynamic_vibration_listener: DynamicGameEventListener::new(vibration_listener),
            dynamic_jukebox_listener: DynamicGameEventListener::new(jukebox_listener),
            move_control: FlyingMoveControl::new(MAX_TURN, HOVERS_IN_PLACE),
        };
        BRAIN_PROVIDER.make_brain(allay.living_base.brain());
        allay
    }

    /// The item the allay holds, which it looks for more of.
    #[must_use]
    pub fn item_in_hand(&self) -> ItemStack {
        self.equipment_in_slot(EquipmentSlot::MainHand)
    }

    /// Whether it holds an item.
    #[must_use]
    pub fn has_item_in_hand(&self) -> bool {
        !self.item_in_hand().is_empty()
    }

    /// The items it carries towards its deposit target.
    #[must_use]
    pub fn inventory_items(&self) -> Vec<ItemStack> {
        self.inventory.lock().store_as_item_list()
    }

    /// Whether it dances to a jukebox.
    #[must_use]
    pub fn is_dancing(&self) -> bool {
        *self.entity_data.lock().dancing.get()
    }

    /// Starts or stops dancing; a panicking allay does not start.
    pub fn set_dancing(&self, is_dancing: bool) {
        if self.is_effective_ai() && (!is_dancing || !self.is_panicking()) {
            self.entity_data.lock().dancing.set(is_dancing);
        }
    }

    /// Whether it may duplicate now, which clients are told.
    #[must_use]
    pub fn can_duplicate(&self) -> bool {
        *self.entity_data.lock().can_duplicate.get()
    }

    /// Ticks left before it may duplicate again.
    #[must_use]
    pub fn duplication_cooldown(&self) -> i64 {
        self.state.lock().duplication_cooldown
    }

    fn set_duplication_cooldown(&self, duplication_cooldown: i64) {
        self.state.lock().duplication_cooldown = duplication_cooldown;
        self.entity_data
            .lock()
            .can_duplicate
            .set(duplication_cooldown == 0);
    }

    fn reset_duplication_cooldown(&self) {
        self.set_duplication_cooldown(DUPLICATION_COOLDOWN_TICKS);
    }

    fn update_duplication_cooldown(&self) {
        let cooldown = self.duplication_cooldown();
        if cooldown > 0 {
            self.set_duplication_cooldown(cooldown - 1);
        }
    }

    /// The jukebox it dances to.
    #[must_use]
    pub fn jukebox_pos(&self) -> Option<BlockPos> {
        self.state.lock().jukebox_pos
    }

    /// Vanilla `setJukeboxPlaying`: dances to the first jukebox heard playing, and stops
    /// when that one, or any while it knows of none, stops.
    pub fn set_jukebox_playing(&self, jukebox: BlockPos, is_playing: bool) {
        if is_playing {
            if !self.is_dancing() {
                self.state.lock().jukebox_pos = Some(jukebox);
                self.set_dancing(true);
            }
            return;
        }

        let stops = {
            let mut state = self.state.lock();
            let stops = state.jukebox_pos.is_none_or(|pos| pos == jukebox);
            if stops {
                state.jukebox_pos = None;
            }
            stops
        };
        if stops {
            self.set_dancing(false);
        }
    }

    /// Vanilla `shouldStopDancing`: no jukebox, out of earshot, or no longer a jukebox.
    fn should_stop_dancing(&self) -> bool {
        let Some(jukebox) = self.jukebox_pos() else {
            return true;
        };
        let Some(world) = self.level() else {
            return true;
        };
        let radius = f64::from(vanilla_game_events::JUKEBOX_PLAY.notification_radius);
        !jukebox.closer_to_center_than(self.position(), radius)
            || world.get_block_state(jukebox).get_block() != &vanilla_blocks::JUKEBOX
    }

    /// Whether `other` is the player it likes.
    fn is_liked_player(&self, other: Option<&dyn Entity>) -> bool {
        let Some(player) = other.and_then(Entity::as_player) else {
            return false;
        };
        self.living_base
            .brain()
            .get_memory(&memory::LIKED_PLAYER)
            .is_some_and(|liked| liked == player.uuid())
    }

    fn is_on_pickup_cooldown(&self) -> bool {
        self.living_base
            .brain()
            .has_memory_value(&memory::ITEM_PICKUP_COOLDOWN_TICKS)
    }

    /// Vanilla `allayConsidersItemEqual`: the same item with the same potion, if any.
    fn allay_considers_item_equal(item1: &ItemStack, item2: &ItemStack) -> bool {
        ItemStack::is_same_item(item1, item2)
            && item1.get(POTION_CONTENTS) == item2.get(POTION_CONTENTS)
    }

    /// Vanilla `duplicateAllay`: a persistent new allay where this one is, both on
    /// cooldown.
    fn duplicate_allay(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let allay = Arc::new(Self::new(
            &vanilla_entities::ALLAY,
            next_entity_id(),
            self.position(),
            Arc::downgrade(&world),
        ));
        allay.snap_to(self.position(), allay.rotation().0, allay.rotation().1);
        allay.set_persistence_required();
        allay.reset_duplication_cooldown();
        self.reset_duplication_cooldown();
        if let Err(error) = world.try_add_entity(allay) {
            log::debug!(
                "failed to add an allay duplicated from {}: {error}",
                self.id()
            );
        }
    }

    /// Vanilla `removeInteractionItem`: `consume(1, player)`.
    fn remove_interaction_item(player: &Player, hand: InteractionHand) {
        if !player.has_infinite_materials() {
            player.inventory.lock().shrink_item_in_hand(hand, 1);
        }
    }

    fn play_interaction_sound(&self, sound: SoundEventRef, player: &Player) {
        if let Some(world) = self.level() {
            world.play_sound_at(
                sound,
                SoundSource::Neutral,
                self.position(),
                INTERACTION_SOUND_VOLUME,
                INTERACTION_SOUND_PITCH,
                Some(player.id()),
            );
        }
    }
}

impl DefaultEntityPush for AllayEntity {}

impl Entity for AllayEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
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
        let Some(world) = self.level() else {
            return;
        };
        ticker::tick(
            &world,
            self.vibrations.vibration_data(),
            self.vibrations.vibration_user(),
        );
        if self.is_panicking() {
            self.set_dancing(false);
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

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn check_fall_damage(
        self: Arc<Self>,
        _vertical_movement: f64,
        _on_ground: bool,
        _on_state: BlockStateId,
        _pos: BlockPos,
        _world: &Arc<World>,
    ) {
    }

    fn is_flapping(&self) -> bool {
        !self.on_ground()
    }

    /// The player it likes is its ally.
    fn considers_entity_as_ally(&self, other: &dyn Entity) -> bool {
        self.is_liked_player(Some(other))
    }

    fn update_dynamic_game_event_listener(
        &self,
        world: &World,
        action: fn(&DynamicGameEventListener, &World),
    ) {
        action(&self.dynamic_vibration_listener, world);
        action(&self.dynamic_jukebox_listener, world);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.write_inventory_to_tag(nbt);
        nbt.insert(
            TAG_LISTENER,
            NbtTag::Compound(self.vibrations.vibration_data().lock().save()),
        );
        nbt.insert(TAG_DUPLICATION_COOLDOWN, self.duplication_cooldown());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.read_inventory_from_tag(nbt);
        *self.vibrations.vibration_data().lock() = nbt
            .compound(TAG_LISTENER)
            .and_then(|data| VibrationData::load(&data))
            .unwrap_or_default();
        // Vanilla reads the saved long as an int.
        self.set_duplication_cooldown(i64::from(
            nbt.int_value(TAG_DUPLICATION_COOLDOWN)
                .unwrap_or(DEFAULT_DUPLICATION_COOLDOWN as i32),
        ));
    }
}

impl LivingEntity for AllayEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn living_synced_data(&self) -> Option<&dyn LivingEntitySyncedData> {
        Some(&self.entity_data)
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

    /// The player it likes cannot hurt it.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_liked_player(source.causing_entity().map(AsRef::as_ref)) {
            return false;
        }
        self.default_hurt_server(world, source, amount)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ALLAY_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ALLAY_DEATH)
    }

    fn sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    fn can_dispenser_equip_into_slot(&self, _slot: EquipmentSlot) -> bool {
        false
    }

    fn equipment_has_changed(&self, previous: &ItemStack, current: &ItemStack) -> bool {
        !Self::allay_considers_item_equal(previous, current)
    }

    /// Drops what it carries and the item it holds, unless that may not drop.
    fn drop_equipment(&self) {
        let carried = self.inventory.lock().remove_all_items();
        for item in carried {
            let _ = self.spawn_at_location(item, 0.0);
        }
        let held = self.item_in_hand();
        if !held.is_empty()
            && !held.has_enchantment_effect(EnchantmentEffectComponent::PreventEquipmentDrop)
        {
            let _ = self.spawn_at_location(held, 0.0);
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::empty());
        }
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    /// Heals every half second, stops dancing once its jukebox stops, and counts its
    /// duplication cooldown down.
    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        if Entity::is_alive(self) && self.tick_count() % HEAL_INTERVAL == 0 {
            self.heal(HEAL_AMOUNT);
        }
        if self.is_dancing()
            && self.should_stop_dancing()
            && self.tick_count() % STOP_DANCING_CHECK_INTERVAL == 0
        {
            self.set_dancing(false);
            self.state.lock().jukebox_pos = None;
        }
        self.update_duplication_cooldown();
        result
    }

    fn travel(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        let speed = self.get_speed();
        self.travel_flying(entity, input, speed, speed, speed)
    }
}

impl Mob for AllayEntity {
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
        AllayAi::update_activity(self);
    }

    fn tick_move_control(&self) {
        self.move_control.tick(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.has_item_in_slot(EquipmentSlot::MainHand) {
            &sound_events::ENTITY_ALLAY_AMBIENT_WITH_ITEM
        } else {
            &sound_events::ENTITY_ALLAY_AMBIENT_WITHOUT_ITEM
        })
    }

    /// Only while holding an item and not just after throwing one.
    fn can_pick_up_loot(&self) -> bool {
        !self.is_on_pickup_cooldown() && self.has_item_in_hand()
    }

    fn get_pickup_reach(&self) -> DVec3 {
        ITEM_PICKUP_REACH
    }

    /// Items like the one it holds, while mobs may grief and it has room.
    fn wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        let held = self.item_in_hand();
        !held.is_empty()
            && self
                .level()
                .is_some_and(|world| world.get_game_rule(&vanilla_game_rules::MOB_GRIEFING))
            && self.inventory.lock().can_add_item(item_stack)
            && Self::allay_considers_item_equal(&held, item_stack)
    }

    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        self.pick_up_item_into_inventory(world, item_entity);
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    /// Duplicates with an amethyst shard while dancing, takes an item from an empty
    /// allay, and gives its item back to an empty main hand.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let interaction_item = player.inventory.lock().get_item_in_hand(hand).clone();
        let item_in_hand = self.item_in_hand();
        if self.is_dancing()
            && REGISTRY
                .items
                .is_in_tag(interaction_item.item(), &ItemTag::DUPLICATES_ALLAYS)
            && self.can_duplicate()
        {
            self.duplicate_allay();
            self.broadcast_entity_event(EntityStatus::InLoveHearts);
            self.play_interaction_sound(&sound_events::BLOCK_AMETHYST_BLOCK_CHIME, player);
            Self::remove_interaction_item(player, hand);
            return InteractionResult::Success;
        }

        if item_in_hand.is_empty() && !interaction_item.is_empty() {
            let item_to_give = interaction_item.copy_with_count(1);
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, item_to_give.clone());
            self.on_equip_item(EquipmentSlot::MainHand, &ItemStack::empty(), &item_to_give);
            Self::remove_interaction_item(player, hand);
            self.play_interaction_sound(&sound_events::ENTITY_ALLAY_ITEM_GIVEN, player);
            self.living_base
                .brain()
                .set_memory(&memory::LIKED_PLAYER, player.uuid());
            return InteractionResult::Success;
        }

        if !item_in_hand.is_empty()
            && hand == InteractionHand::MainHand
            && interaction_item.is_empty()
        {
            let animation = self.interact_animation(InteractionHand::MainHand);
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::empty());
            self.play_interaction_sound(&sound_events::ENTITY_ALLAY_ITEM_TAKEN, player);
            self.swing(InteractionHand::MainHand, animation, false);
            let carried = self.inventory.lock().remove_all_items();
            for item in carried {
                BehaviorUtils::throw_item(self, item, self.position());
            }
            self.living_base.brain().erase_memory(&memory::LIKED_PLAYER);
            let mut returned = item_in_hand;
            let _ = player.inventory.lock().add(&mut returned);
            return InteractionResult::Success;
        }

        InteractionResult::Pass
    }
}

impl PathfinderMob for AllayEntity {
    fn should_stay_close_to_leash_holder(&self) -> bool {
        false
    }
}

impl InventoryCarrier for AllayEntity {
    fn inventory(&self) -> &SyncMutex<SimpleContainer> {
        &self.inventory
    }
}
