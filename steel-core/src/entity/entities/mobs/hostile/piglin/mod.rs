//! Vanilla `Piglin` and `PiglinBrute`: the Nether's gold-loving bartering mobs.

mod ai;
mod behaviors;
mod brute;
mod sensor;

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

pub use ai::PiglinAi;
pub use brute::PiglinBruteEntity;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::components::SwingAnimation;
use steel_registry::data_components::vanilla_components::KINETIC_WEAPON;
use steel_registry::enchantment_effect::EnchantmentEffectComponent;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PiglinEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::RandomSource;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::path::PathType;
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::inventory_carrier::InventoryCarrier;
use crate::entity::monster::{CrossbowAttackMob, RangedAttackMob};
use crate::entity::piglin::{FIRE_IN_NEIGHBOR_MALUS, FIRE_MALUS};
use crate::entity::{
    AbstractPiglin, DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose,
    EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster,
    PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, entity_loot_ref, living_loot_equipment,
    mob_item_use, sync_dirty_mob_effects,
};
use crate::inventory::container::SimpleContainer;
use crate::inventory::equipment::EquipmentSlot;
use crate::loot::{LootContext, vanilla_loot_tables};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
/// Vanilla `SPEED_MODIFIER_BABY`: babies run a fifth faster.
const SPEED_MODIFIER_BABY_ID: Identifier = Identifier::vanilla_static("baby");
const SPEED_MODIFIER_BABY: f64 = 0.2;
/// Vanilla `CHANCE_OF_WEARING_EACH_ARMOUR_ITEM`.
const CHANCE_OF_WEARING_EACH_ARMOUR_ITEM: f32 = 0.1;
/// Vanilla `MAX_PASSENGERS_ON_ONE_HOGLIN`.
const MAX_PASSENGERS_ON_ONE_HOGLIN: i32 = 3;
/// Vanilla `PROBABILITY_OF_SPAWNING_AS_BABY`.
const PROBABILITY_OF_SPAWNING_AS_BABY: f32 = 0.2;
/// Vanilla `PROBABILITY_OF_SPAWNING_WITH_CROSSBOW_INSTEAD_OF_SWORD`.
const PROBABILITY_OF_SPAWNING_WITH_CROSSBOW: f32 = 0.5;
/// Vanilla `createSpawnWeapon`: one sword in ten is a golden spear.
const GOLDEN_SPEAR_ROLL: i32 = 10;
/// Vanilla `INVENTORY_SIZE`.
const INVENTORY_SIZE: usize = 8;
/// Vanilla `performRangedAttack`: `performCrossbowAttack(this, 1.6F)`.
const CROSSBOW_POWER: f32 = 1.6;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const IS_BABY_TAG: &str = "IsBaby";
const CANNOT_HUNT_TAG: &str = "CannotHunt";
const BABY_VEHICLE_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.1875, 0.0)];
/// Vanilla `BABY_DIMENSIONS`.
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    0.49,
    0.98,
    0.78,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);

static BRAIN_SENSORS: [SensorType<PiglinEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::nearest_items(),
    SensorType::hurt_by(),
    sensor::piglin_specific_sensor(),
];
static BRAIN_MEMORIES: [memory::MemoryKey; 6] = [
    memory::UNIVERSAL_ANGER.key(),
    memory::ATE_RECENTLY.key(),
    memory::SPEAR_FLEEING_TIME.key(),
    memory::SPEAR_FLEEING_POSITION.key(),
    memory::SPEAR_CHARGE_POSITION.key(),
    memory::SPEAR_ENGAGE_TIME.key(),
];
static BRAIN_PROVIDER: BrainProvider<PiglinEntity> =
    BrainProvider::with_memories(&BRAIN_MEMORIES, &BRAIN_SENSORS, PiglinAi::activities);

/// A piglin.
#[entity_behavior(class = "Piglin", spawn_rule)]
pub struct PiglinEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<PiglinEntityData>,
    inventory: SyncMutex<SimpleContainer>,
    cannot_hunt: AtomicBool,
    time_in_overworld: AtomicI32,
}

// SAFETY: The owner-scoped type key uniquely identifies PiglinEntity.
unsafe impl DowncastType for PiglinEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/piglin");
}

/// Vanilla `checkPiglinSpawnRules`: anywhere but on nether wart blocks.
pub(crate) fn check_piglin_spawn_rules(
    _entity_type: EntityTypeRef,
    level: &dyn ServerLevelAccessor,
    _spawn_reason: EntitySpawnReason,
    pos: BlockPos,
    _random: &mut RandomSource,
) -> bool {
    level.get_block_state(pos.below()).get_block() != &vanilla_blocks::NETHER_WART_BLOCK
}

/// Vanilla `AbstractPiglin`'s constructor: loot pickup, doors and fire.
pub(crate) fn init_abstract_piglin(mob_base: &MobBase) {
    *mob_base.can_pick_up_loot().lock() = true;
    mob_base.navigation().lock().set_can_open_doors(true);
    let mut malus = mob_base.pathfinding_malus().lock();
    malus.set(PathType::FireInNeighbor, FIRE_IN_NEIGHBOR_MALUS);
    malus.set(PathType::Fire, FIRE_MALUS);
}

impl PiglinEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = check_piglin_spawn_rules;

    /// Creates a new piglin.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved piglin.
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
        init_abstract_piglin(&mob_base);
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = PiglinEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let piglin = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            inventory: SyncMutex::new(SimpleContainer::new(INVENTORY_SIZE)),
            cannot_hunt: AtomicBool::new(false),
            time_in_overworld: AtomicI32::new(0),
        };
        BRAIN_PROVIDER.make_brain(piglin.living_base.brain());
        piglin
    }

    /// Vanilla `canHunt`, as a body predicate.
    pub(crate) fn can_hunt_now(piglin: &Self) -> bool {
        !piglin.cannot_hunt.load(Ordering::Relaxed)
    }

    /// Vanilla `isDancing`.
    #[must_use]
    pub fn is_dancing(&self) -> bool {
        *self.entity_data.lock().is_dancing.get()
    }

    /// Vanilla `setDancing`.
    pub fn set_dancing(&self, dancing: bool) {
        self.entity_data.lock().is_dancing.set(dancing);
    }

    /// Vanilla `isChargingCrossbow`.
    #[must_use]
    pub fn is_charging_crossbow(&self) -> bool {
        *self.entity_data.lock().is_charging_crossbow.get()
    }

    /// Vanilla `holdInMainHand`: kept and dropped on death.
    pub(crate) fn hold_in_main_hand(&self, item_stack: ItemStack) {
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item_stack);
        self.set_guaranteed_drop(EquipmentSlot::MainHand);
        self.set_persistence_required();
    }

    /// Vanilla `holdInOffHand`: anything but bartering gold makes it stay.
    pub(crate) fn hold_in_off_hand(&self, item_stack: ItemStack) {
        let is_gold = PiglinAi::is_barter_currency(&item_stack);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::OffHand, item_stack);
        self.set_guaranteed_drop(EquipmentSlot::OffHand);
        if !is_gold {
            self.set_persistence_required();
        }
    }

    /// Vanilla `addToInventory`: returns what does not fit.
    pub(crate) fn add_to_inventory(&self, item_stack: &ItemStack) -> ItemStack {
        self.inventory.lock().add_item(item_stack)
    }

    /// Vanilla `canAddToInventory`.
    pub(crate) fn can_add_to_inventory(&self, item_stack: &ItemStack) -> bool {
        self.inventory.lock().can_add_item(item_stack)
    }

    /// Vanilla `Entity.take`: shows the pickup to nearby players.
    pub(crate) fn take_item(&self, world: &World, item_entity: &ItemEntity, count: i32) {
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), count),
            None,
        );
    }

    /// Vanilla `swing(OFF_HAND, SwingAnimation.DEFAULT)`.
    pub(crate) fn swing_off_hand(&self) {
        let _ = self.swing(InteractionHand::OffHand, SwingAnimation::DEFAULT, false);
    }

    /// Vanilla `getBarterResponseItems`: a roll of the bartering loot table.
    pub(crate) fn barter_response_items(&self, world: &World) -> Vec<ItemStack> {
        let table = &vanilla_loot_tables::GAMEPLAY_PIGLIN_BARTERING;
        world
            .with_loot_random(Some(table), 0, |rng| {
                let equipment = living_loot_equipment(self);
                let mut context = LootContext::new(rng)
                    .with_world(world)
                    .with_game_time(world.game_time())
                    .with_this_entity(entity_loot_ref(self, Some(&equipment)));
                table.get_random_items(&mut context)
            })
            .unwrap_or_else(|error| {
                log::error!("Failed to roll piglin bartering loot: {error}");
                Vec::new()
            })
    }

    /// Vanilla `canReplaceCurrentItem(ItemStack)`: against what the item's slot holds.
    pub(crate) fn can_replace_current_item_in_slot(&self, item_stack: &ItemStack) -> bool {
        let slot = self.get_equipment_slot_for_item(item_stack);
        let current = self.equipment_in_slot(slot);
        self.can_replace_current_item(item_stack, &current, slot)
    }

    fn preferred_weapon_tag(&self) -> Option<Identifier> {
        (!self.is_baby()).then_some(ItemTag::PIGLIN_PREFERRED_WEAPONS)
    }

    /// Vanilla `createSpawnWeapon`: a crossbow, or a golden sword or (rarely) spear.
    fn create_spawn_weapon() -> ItemStack {
        let item = if rand::random::<f32>() < PROBABILITY_OF_SPAWNING_WITH_CROSSBOW {
            &vanilla_items::CROSSBOW
        } else if rand::random_range(0..GOLDEN_SPEAR_ROLL) == 0 {
            &vanilla_items::GOLDEN_SPEAR
        } else {
            &vanilla_items::GOLDEN_SWORD
        };
        ItemStack::new(item)
    }

    fn maybe_wear_armor(&self, slot: EquipmentSlot, item: ItemStack) {
        if rand::random::<f32>() < CHANCE_OF_WEARING_EACH_ARMOUR_ITEM {
            self.living_base.equipment().lock().set(slot, item);
        }
    }

    fn drop_inventory(&self) {
        let items = self.inventory.lock().remove_all_items();
        for item in items {
            let _ = self.spawn_at_location(item, 0.0);
        }
    }

    /// Vanilla `getTopPassenger`: the rider `counter` levels up the stack.
    fn top_passenger(vehicle: &SharedEntity, counter: i32) -> SharedEntity {
        match vehicle.first_passenger() {
            Some(passenger) if counter != 1 => Self::top_passenger(&passenger, counter - 1),
            _ => SharedEntity::clone(vehicle),
        }
    }
}

impl AbstractPiglin for PiglinEntity {
    fn time_in_overworld(&self) -> &AtomicI32 {
        &self.time_in_overworld
    }

    fn can_hunt(&self) -> bool {
        Self::can_hunt_now(self)
    }

    fn is_immune_to_zombification(&self) -> bool {
        *self
            .entity_data
            .lock()
            .abstract_piglin
            .immune_to_zombification
            .get()
    }

    fn set_immune_to_zombification(&self, immune: bool) {
        self.entity_data
            .lock()
            .abstract_piglin
            .immune_to_zombification
            .set(immune);
    }

    fn play_converted_sound(&self) {
        self.make_sound(Some(&sound_events::ENTITY_PIGLIN_CONVERTED_TO_ZOMBIFIED));
    }

    /// Vanilla `Piglin.finishConversion`: drops the admired item and the inventory.
    fn finish_conversion(&self, _world: &World) {
        PiglinAi::cancel_admiring(self);
        self.drop_inventory();
        self.convert_to_zombified_piglin();
    }
}

impl InventoryCarrier for PiglinEntity {
    fn inventory(&self) -> &SyncMutex<SimpleContainer> {
        &self.inventory
    }
}

impl RangedAttackMob for PiglinEntity {
    fn perform_ranged_attack(&self, entity: &SharedEntity, _target: &SharedEntity, _power: f32) {
        self.perform_crossbow_attack(entity, CROSSBOW_POWER);
    }
}

impl CrossbowAttackMob for PiglinEntity {
    fn set_charging_crossbow(&self, charging: bool) {
        self.entity_data.lock().is_charging_crossbow.set(charging);
    }

    fn on_crossbow_attack_performed(&self) {
        self.set_no_action_time(0);
    }
}

impl DefaultEntityPush for PiglinEntity {}

impl Entity for PiglinEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if self.is_baby() {
            BABY_DIMENSIONS.scale(scale)
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_PIGLIN_STEP, STEP_VOLUME, STEP_PITCH);
    }

    /// Vanilla `startRiding`: a baby climbs to the top of a hoglin's rider stack.
    fn ride_target_for(&self, vehicle: &SharedEntity) -> SharedEntity {
        if self.is_baby() && vehicle.entity_type() == &vanilla_entities::HOGLIN {
            Self::top_passenger(vehicle, MAX_PASSENGERS_ON_ONE_HOGLIN)
        } else {
            SharedEntity::clone(vehicle)
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_abstract_piglin(nbt);
        nbt.insert(IS_BABY_TAG, self.is_baby());
        nbt.insert(CANNOT_HUNT_TAG, self.cannot_hunt.load(Ordering::Relaxed));
        self.write_inventory_to_tag(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_abstract_piglin(nbt);
        let flag = |name: &str| nbt.byte_value(name).is_some_and(|value| value != 0);
        self.set_baby(flag(IS_BABY_TAG));
        self.cannot_hunt
            .store(flag(CANNOT_HUNT_TAG), Ordering::Relaxed);
        self.read_inventory_from_tag(nbt);
    }
}

impl LivingEntity for PiglinEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    fn is_baby(&self) -> bool {
        *self.entity_data.lock().baby.get()
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let was_hurt = self.default_hurt_server(world, source, amount);
        if was_hurt
            && let Some(attacker) = source.causing_entity()
            && attacker.as_living_entity().is_some()
        {
            PiglinAi::was_hurt_by(world, self, attacker);
        }
        was_hurt
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PIGLIN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PIGLIN_DEATH)
    }

    fn base_experience_reward(&self) -> i32 {
        self.xp_reward()
    }

    /// Vanilla `dropCustomDeathLoot`: the inventory spills out too.
    fn drop_custom_death_loot(&self, source: &DamageSource, killed_by_player: bool) {
        self.drop_custom_death_loot_mob(source, killed_by_player);
        self.drop_inventory();
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        mob_item_use::tick_using_item(self, entity);
        Monster::monster_ai_step(self, entity)
    }

    fn is_using_item(&self) -> bool {
        self.living_base.active_item_use().is_some()
    }
}

impl Mob for PiglinEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `setBaby`: babies run faster.
    fn set_baby(&self, baby: bool) {
        self.entity_data.lock().baby.set(baby);
        self.refresh_dimensions();
        let mut attributes = self.attributes().lock();
        attributes.remove_modifier(vanilla_attributes::MOVEMENT_SPEED, &SPEED_MODIFIER_BABY_ID);
        if baby {
            attributes.add_modifier(
                vanilla_attributes::MOVEMENT_SPEED,
                AttributeModifier {
                    id: SPEED_MODIFIER_BABY_ID,
                    amount: SPEED_MODIFIER_BABY,
                    operation: AttributeModifierOperation::AddMultipliedBase,
                },
                false,
            );
        }
    }

    /// Vanilla `getTarget`: the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()))
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        PiglinAi::update_activity(self);
        self.tick_piglin_conversion(&world);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        PiglinAi::sound_for_current_activity(self)
    }

    /// Vanilla `AbstractPiglin.playAmbientSound`: only while idle.
    fn play_ambient_sound(&self) {
        if PiglinAi::is_idle(self) {
            self.make_sound(self.ambient_sound());
        }
    }

    fn get_preferred_weapon_type(&self) -> Option<Identifier> {
        self.preferred_weapon_tag()
    }

    fn can_use_non_melee_weapon(&self, item: &ItemStack) -> bool {
        item.is(&vanilla_items::CROSSBOW) || item.get(KINETIC_WEAPON).is_some()
    }

    /// Vanilla `wantsToPickUp`.
    fn wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        self.level()
            .is_some_and(|world| PiglinAi::mob_griefing(&world))
            && self.can_pick_up_loot()
            && PiglinAi::wants_to_pickup(self, item_stack)
    }

    /// Vanilla `canReplaceCurrentItem`: loved and preferred items win over the rest.
    fn can_replace_current_item(
        &self,
        new_item_stack: &ItemStack,
        current_item_stack: &ItemStack,
        slot: EquipmentSlot,
    ) -> bool {
        if current_item_stack.has_enchantment_effect(EnchantmentEffectComponent::PreventArmorChange)
        {
            return false;
        }
        let preferred = self.preferred_weapon_tag();
        let wanted = |stack: &ItemStack| {
            PiglinAi::is_loved_item(stack)
                || preferred
                    .as_ref()
                    .is_some_and(|tag| stack.item().has_tag(tag))
        };
        let new_wanted = wanted(new_item_stack);
        let current_wanted = wanted(current_item_stack);
        if new_wanted && !current_wanted {
            true
        } else if !new_wanted && current_wanted {
            false
        } else {
            self.mob_can_replace_current_item(new_item_stack, current_item_stack, slot)
        }
    }

    /// Vanilla `pickUpItem`.
    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        // TODO(advancements): vanilla `onItemPickup` fires the thrown-item trigger here.
        PiglinAi::pick_up_item(world, self, item_entity);
    }

    /// Vanilla `populateDefaultEquipmentSlots`: an adult may wear golden armor.
    fn populate_default_equipment_slots(&self, _difficulty: DifficultyInstance) {
        if !self.is_adult() {
            return;
        }
        self.maybe_wear_armor(
            EquipmentSlot::Head,
            ItemStack::new(&vanilla_items::GOLDEN_HELMET),
        );
        self.maybe_wear_armor(
            EquipmentSlot::Chest,
            ItemStack::new(&vanilla_items::GOLDEN_CHESTPLATE),
        );
        self.maybe_wear_armor(
            EquipmentSlot::Legs,
            ItemStack::new(&vanilla_items::GOLDEN_LEGGINGS),
        );
        self.maybe_wear_armor(
            EquipmentSlot::Feet,
            ItemStack::new(&vanilla_items::GOLDEN_BOOTS),
        );
    }

    /// Vanilla `finalizeSpawn`.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if spawn_reason != EntitySpawnReason::Structure {
            if rand::random::<f32>() < PROBABILITY_OF_SPAWNING_AS_BABY {
                self.set_baby(true);
            } else if self.is_adult() {
                self.living_base
                    .equipment()
                    .lock()
                    .set(EquipmentSlot::MainHand, Self::create_spawn_weapon());
            }
        }
        PiglinAi::init_memories(self);
        self.populate_default_equipment_slots(difficulty);
        self.populate_default_equipment_enchantments(difficulty);
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `mobInteract`: offered gold is taken to barter.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        PiglinAi::mob_interact(self, player, hand)
    }
}

impl Monster for PiglinEntity {}

impl PathfinderMob for PiglinEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        self.get_walk_target_value_monster(pos, level)
    }
}

#[cfg(test)]
mod tests;
