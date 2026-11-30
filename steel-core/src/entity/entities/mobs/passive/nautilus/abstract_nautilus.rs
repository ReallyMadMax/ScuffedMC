//! Vanilla `AbstractNautilus`: a tamable sea mount that a saddled rider steers and dashes
//! with, and whose rider breathes underwater.
//!
//! Vanilla `Nautilus` and `ZombieNautilus` share it through the
//! `abstract_nautilus_entity!` glue.

use std::mem;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_math::{DEG_TO_RAD, trig, wrap_degrees};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_blocks,
    vanilla_game_events, vanilla_items, vanilla_mob_effects,
};
use steel_utils::BlockPos;
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::{Shared, SyncMutex};
use steel_utils::types::InteractionHand;

use super::NautilusAi;
use crate::behavior::{ITEM_BEHAVIORS, InteractionResult};
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, LivingEntityBase, Mob, MobEffectInstance, MoverType,
    SharedEntity, TamableAnimal,
};
use crate::fluid::get_fluid_state_from_block;
use crate::inventory::container::SimpleContainer;
use crate::inventory::equipment::{EntityEquipment, EquipmentSlot, OwnedEntityEquipment};
use crate::inventory::lock::ContainerRef;
use crate::inventory::menu::kinds::open_nautilus_inventory;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::player::player_inventory::Prediction;
use crate::world::{LevelReader, World};

/// Vanilla `DASH_COOLDOWN_TICKS`: ticks between dashes.
pub const DASH_COOLDOWN_TICKS: i32 = 40;
/// Vanilla `DASH_MINIMUM_DURATION_TICKS`: a dash shows for at least this many ticks.
const DASH_MINIMUM_DURATION_TICKS: i32 = 5;
/// Vanilla `DASH_MOMENTUM_IN_WATER` and `DASH_MOMENTUM_ON_LAND`.
const DASH_MOMENTUM_IN_WATER: f32 = 1.2;
const DASH_MOMENTUM_ON_LAND: f32 = 0.5;
/// Vanilla `SMALL_RESTRICTION_RADIUS` and `LARGE_RESTRICTION_RADIUS`, in blocks.
const SMALL_RESTRICTION_RADIUS: i32 = 16;
const LARGE_RESTRICTION_RADIUS: i32 = 32;
/// Vanilla `RESTRICTION_RADIUS_BUFFER`: the home moves once this far beyond its radius.
const RESTRICTION_RADIUS_BUFFER: i32 = 8;
/// Vanilla `EFFECT_DURATION` and `EFFECT_REFRESH_RATE`, in ticks: the rider's breath.
const EFFECT_DURATION: i32 = 60;
const EFFECT_REFRESH_RATE: i64 = 40;
const EFFECT_AMPLIFIER: i32 = 0;
/// Vanilla `NAUTILUS_WATER_RESISTANCE`: swimming keeps this much of its speed per tick.
const NAUTILUS_WATER_RESISTANCE: f64 = 0.9;
/// Vanilla `RIDDEN_SPEED_MODIFIER_IN_WATER` and `RIDDEN_SPEED_MODIFIER_ON_LAND`.
const RIDDEN_SPEED_MODIFIER_IN_WATER: f32 = 0.0325;
const RIDDEN_SPEED_MODIFIER_ON_LAND: f32 = 0.02;
/// Steering backwards pitches and moves at this fraction of forwards.
const RIDDEN_BACKWARDS_SCALE: f32 = -0.5;
/// The nautilus pitches by this fraction of its rider's pitch.
const RIDDEN_PITCH_SCALE: f32 = 0.5;
/// The nautilus turns this fraction of the way towards its rider's yaw each tick.
const RIDDEN_TURN_SPEED: f32 = 0.5;
/// Vanilla `tryToTame`: one feeding in this many tames it.
const TAMING_CHANCE_BOUND: u32 = 3;
/// Vanilla `feed(player, hand, stack, 2.0F, 1.0F)`: fish heal twice their nutrition,
/// buckets one health.
const FEED_HEALING_FACTOR: f32 = 2.0;
const FEED_DEFAULT_HEAL: f32 = 1.0;
/// Vanilla `checkNautilusSpawnRules`: from 25 to 5 blocks below sea level.
const MAX_SPAWN_DEPTH: i32 = 25;
const MIN_SPAWN_DEPTH: i32 = 5;

/// The unsynced dash state of a nautilus.
#[derive(Debug, Default)]
struct AbstractNautilusState {
    dash_cooldown: i32,
    player_jump_pending_scale: f32,
}

/// The unsynced state every nautilus shares.
pub struct AbstractNautilusBase {
    state: SyncMutex<AbstractNautilusState>,
    /// Vanilla `inventory`: the chest, empty with no inventory columns.
    inventory: Shared<SimpleContainer>,
    /// The saddle and body armor the inventory menu edits.
    equipment: Shared<OwnedEntityEquipment>,
}

impl AbstractNautilusBase {
    /// A nautilus without a dash cooldown, its chest sized for its inventory columns.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SyncMutex::default(),
            inventory: Arc::new(SyncMutex::new(SimpleContainer::new(inventory_size(
                INVENTORY_COLUMNS,
            )))),
            equipment: Arc::new(SyncMutex::new(OwnedEntityEquipment::new())),
        }
    }

    /// The living state of a new `entity_type` nautilus, its equipment backed by this
    /// nautilus's equipment container.
    #[must_use]
    pub fn new_living_base(&self, entity_type: EntityTypeRef) -> LivingEntityBase {
        let equipment: Shared<dyn EntityEquipment> = Arc::clone(&self.equipment) as _;
        LivingEntityBase::with_equipment(entity_type, equipment)
    }

    /// The equipment the saddle and armor slots edit.
    #[must_use]
    pub const fn equipment(&self) -> &Shared<OwnedEntityEquipment> {
        &self.equipment
    }

    /// Vanilla `inventory`.
    #[must_use]
    pub fn inventory(&self) -> Shared<SimpleContainer> {
        Arc::clone(&self.inventory)
    }
}

impl Default for AbstractNautilusBase {
    fn default() -> Self {
        Self::new()
    }
}

/// Vanilla `getInventoryColumns`: a nautilus carries no chest.
const INVENTORY_COLUMNS: usize = 0;
/// Vanilla `AbstractMountInventoryMenu.getInventorySize`: a chest has three rows.
const INVENTORY_ROWS: usize = 3;

/// Vanilla `AbstractMountInventoryMenu.getInventorySize`.
const fn inventory_size(columns: usize) -> usize {
    columns * INVENTORY_ROWS
}

/// A nautilus (vanilla `AbstractNautilus`).
///
/// Implementors back [`Self::synced_dash`] with their synced `AbstractNautilusEntityData`.
pub trait AbstractNautilus: TamableAnimal {
    /// The unsynced dash state.
    fn abstract_nautilus_base(&self) -> &AbstractNautilusBase;

    /// The synced dash flag (vanilla `DASH`).
    fn synced_dash(&self) -> bool;

    /// Sets the synced dash flag without starting the cooldown.
    fn set_synced_dash(&self, dashing: bool);

    /// Saves what this kind of nautilus adds to vanilla `addAdditionalSaveData`.
    fn save_nautilus_kind(&self, _nbt: &mut NbtCompound) {}

    /// Loads what this kind of nautilus adds to vanilla `readAdditionalSaveData`.
    fn load_nautilus_kind(&self, _nbt: BorrowedNbtCompoundView<'_, '_>) {}

    /// The sound of a dash starting.
    fn dash_sound(&self) -> Option<SoundEventRef> {
        None
    }

    /// The sound of the dash recharging.
    fn dash_ready_sound(&self) -> Option<SoundEventRef> {
        None
    }

    /// Whether it is dashing.
    fn is_dashing(&self) -> bool {
        self.synced_dash()
    }

    /// Sets the dash flag. A change after the first tick starts the cooldown, as vanilla's
    /// `onSyncedDataUpdated` does.
    fn set_dashing(&self, dashing: bool) {
        if self.synced_dash() == dashing {
            return;
        }
        self.set_synced_dash(dashing);
        if !self.is_first_tick() {
            let mut state = self.abstract_nautilus_base().state.lock();
            if state.dash_cooldown == 0 {
                state.dash_cooldown = DASH_COOLDOWN_TICKS;
            }
        }
    }

    /// Ticks until it can dash again (vanilla `getJumpCooldown`).
    fn dash_cooldown(&self) -> i32 {
        self.abstract_nautilus_base().state.lock().dash_cooldown
    }

    /// Vanilla `isFood`: taming items tame a wild adult; nautilus food feeds the rest.
    fn is_nautilus_food(&self, item_stack: &ItemStack) -> bool {
        let tag = if !self.is_tame() && !AgeableMob::is_baby(self) {
            &ItemTag::NAUTILUS_TAMING_ITEMS
        } else {
            &ItemTag::NAUTILUS_FOOD
        };
        REGISTRY.items.is_in_tag(item_stack.item(), tag)
    }

    /// Vanilla `usePlayerItem`: a fish bucket leaves its water behind.
    fn nautilus_use_player_item(&self, player: &Player, hand: InteractionHand) {
        let is_bucket_food = {
            let inventory = player.inventory.lock();
            REGISTRY.items.is_in_tag(
                inventory.get_item_in_hand(hand).item(),
                &ItemTag::NAUTILUS_BUCKET_FOOD,
            )
        };
        if !is_bucket_food {
            self.default_use_player_item(player, hand);
            return;
        }
        let overflow = player.inventory.lock().apply_filled_result(
            hand,
            ItemStack::new(&vanilla_items::WATER_BUCKET),
            player.has_infinite_materials(),
            true,
        );
        if !overflow.is_empty() {
            let _ = player.drop_item(overflow, false, Prediction::Predicted);
        }
    }

    /// Vanilla `checkNautilusSpawnRules`: in water from 25 to 5 blocks below sea level,
    /// with water above and below.
    fn check_nautilus_spawn_rules(level: &(impl LevelReader + ?Sized), pos: BlockPos) -> bool
    where
        Self: Sized,
    {
        let sea_level = level.sea_level();
        pos.y() >= sea_level - MAX_SPAWN_DEPTH
            && pos.y() <= sea_level - MIN_SPAWN_DEPTH
            && get_fluid_state_from_block(level.get_block_state(pos.below())).is_water()
            && level.get_block_state(pos.above()).get_block() == &vanilla_blocks::WATER
    }

    /// Vanilla `canUseSlot`: only a living, tame adult wears a saddle or armor.
    fn nautilus_can_use_slot(&self, slot: EquipmentSlot) -> bool {
        if slot != EquipmentSlot::Saddle && slot != EquipmentSlot::Body {
            return true;
        }
        Entity::is_alive(self) && !AgeableMob::is_baby(self) && self.is_tame()
    }

    /// Vanilla `getControllingPassenger`: a saddled nautilus is steered by its first
    /// rider if that is a player.
    fn nautilus_controlling_passenger(&self) -> Option<SharedEntity> {
        if self.is_saddled()
            && let Some(passenger) = self.first_passenger()
            && passenger.as_player().is_some()
        {
            return Some(passenger);
        }
        self.controlling_passenger_mob()
    }

    /// Vanilla `getRiddenInput`: strafes sideways and swims where the rider looks when
    /// moving forwards, at half speed backwards.
    fn nautilus_ridden_input(&self, controller: &Player) -> DVec3 {
        let input = controller.travel_input();
        let strafe = input.sideways();
        let mut forward = 0.0;
        let mut up = 0.0;
        if input.forward() != 0.0 {
            let x_rot = controller.rotation().1 * DEG_TO_RAD;
            let mut forward_look = trig::cos(x_rot);
            let mut up_look = -trig::sin(x_rot);
            if input.forward() < 0.0 {
                forward_look *= RIDDEN_BACKWARDS_SCALE;
                up_look *= RIDDEN_BACKWARDS_SCALE;
            }
            up = up_look;
            forward = forward_look;
        }
        DVec3::new(f64::from(strafe), f64::from(up), f64::from(forward))
    }

    /// Vanilla `tickRidden`: turns halfway towards the rider's yaw, takes half its pitch
    /// and, where it simulates its own movement, dashes on a pending rider jump.
    fn nautilus_tick_ridden(&self, controller: &Player) {
        let (target_y_rot, target_x_rot) = controller.rotation();
        let x_rot = target_x_rot * RIDDEN_PITCH_SCALE;
        let mut y_rot = self.rotation().0;
        y_rot += wrap_degrees(target_y_rot - y_rot) * RIDDEN_TURN_SPEED;
        self.set_rotation((y_rot, x_rot));
        let (_, old_x_rot) = self.base().old_rotation();
        self.base().set_old_rotation((y_rot, old_x_rot));
        self.set_y_body_rot(y_rot);
        self.set_y_head_rot(y_rot);
        if self.can_simulate_movement() {
            let pending = {
                let mut state = self.abstract_nautilus_base().state.lock();
                mem::take(&mut state.player_jump_pending_scale)
            };
            if pending > 0.0 && !self.is_jumping() {
                self.execute_riders_jump(pending, controller);
            }
        }
    }

    /// Vanilla `getRiddenSpeed`.
    fn nautilus_ridden_speed(&self) -> f32 {
        let movement_speed = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
        let modifier = if self.is_in_water() {
            RIDDEN_SPEED_MODIFIER_IN_WATER
        } else {
            RIDDEN_SPEED_MODIFIER_ON_LAND
        };
        modifier * movement_speed
    }

    /// Vanilla `travelInWater`: swims with its own speed and water resistance.
    fn nautilus_travel_in_water(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        self.move_relative(self.get_speed(), input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * NAUTILUS_WATER_RESISTANCE);
        result
    }

    /// Vanilla `doPlayerRide`: mounts `player`, forgetting its home unless that worked.
    fn do_player_ride(&self, player: &Player) {
        if let Some(world) = self.level()
            && let Some(vehicle) = world.get_entity_by_id(self.id())
        {
            player.start_riding(&vehicle);
        }
        if !self.is_vehicle() {
            self.clear_home();
        }
    }

    /// Vanilla `getNautilusRestrictionRadius`.
    fn nautilus_restriction_radius(&self) -> i32 {
        if !AgeableMob::is_baby(self) && !self.has_item_in_slot(EquipmentSlot::Saddle) {
            LARGE_RESTRICTION_RADIUS
        } else {
            SMALL_RESTRICTION_RADIUS
        }
    }

    /// Vanilla `checkRestriction`: keeps a free tame nautilus's home around where it is.
    fn check_restriction(&self) {
        if self.is_leashed() || self.is_vehicle() || !self.is_tame() {
            return;
        }
        let radius = self.nautilus_restriction_radius();
        let block_position = self.block_position();
        if !self.has_home()
            || !self.home_position().closer_than(
                block_position,
                f64::from(radius + RESTRICTION_RADIUS_BUFFER),
            )
            || radius != self.home_radius()
        {
            self.set_home_to(block_position, radius);
        }
    }

    /// Vanilla `applyEffects`: keeps its rider breathing underwater.
    fn apply_rider_effects(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(passenger) = self.first_passenger() else {
            return;
        };
        let Some(player) = passenger.as_player() else {
            return;
        };
        let has_effect = player.has_mob_effect(vanilla_mob_effects::BREATH_OF_THE_NAUTILUS);
        let should_refresh = world.game_time() % EFFECT_REFRESH_RATE == 0;
        if !has_effect || should_refresh {
            let _ = player.add_mob_effect(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::BREATH_OF_THE_NAUTILUS,
                    EFFECT_DURATION,
                    EFFECT_AMPLIFIER,
                )
                .with_ambient(true)
                .with_visible(true)
                .with_show_icon(true),
            );
        }
    }

    /// Vanilla `AbstractNautilus.tick` after `super.tick`: the rider's breath, the end of
    /// a dash and its recharge. The bubble trail is client-side.
    fn tick_abstract_nautilus(&self) {
        self.apply_rider_effects();
        if self.is_dashing()
            && self.dash_cooldown() < DASH_COOLDOWN_TICKS - DASH_MINIMUM_DURATION_TICKS
        {
            self.set_dashing(false);
        }
        let ready = {
            let mut state = self.abstract_nautilus_base().state.lock();
            if state.dash_cooldown > 0 {
                state.dash_cooldown -= 1;
                state.dash_cooldown == 0
            } else {
                false
            }
        };
        if ready {
            self.make_sound(self.dash_ready_sound());
        }
    }

    /// Vanilla `canJump`: only a saddled nautilus dashes.
    fn nautilus_can_jump(&self) -> bool {
        self.is_saddled()
    }

    /// Vanilla `onPlayerJump`: a charged rider jump becomes a pending dash.
    fn nautilus_on_player_jump(&self, jump_amount: i32, pending_scale: f32) {
        if self.is_saddled() && self.dash_cooldown() <= 0 {
            let _ = jump_amount;
            self.abstract_nautilus_base()
                .state
                .lock()
                .player_jump_pending_scale = pending_scale;
        }
    }

    /// Vanilla `handleStartJump`: the rider's dash announced by the client.
    fn nautilus_handle_start_jump(&self) {
        self.make_sound(self.dash_sound());
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.set_dashing(true);
    }

    /// Vanilla `executeRidersJump`: lunges where the rider looks.
    fn execute_riders_jump(&self, amount: f32, controller: &Player) {
        let momentum = if self.is_in_water() {
            DASH_MOMENTUM_IN_WATER
        } else {
            DASH_MOMENTUM_ON_LAND
        };
        let movement_speed = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let scale =
            f64::from(momentum * amount) * movement_speed * f64::from(self.block_speed_factor());
        self.set_velocity(self.velocity() + controller.look_angle() * scale);
        self.abstract_nautilus_base().state.lock().dash_cooldown = DASH_COOLDOWN_TICKS;
        self.set_dashing(true);
        self.mark_velocity_sync();
    }

    /// Vanilla `getInventoryColumns`.
    fn inventory_columns(&self) -> usize {
        INVENTORY_COLUMNS
    }

    /// Vanilla `hasInventoryChanged`: whether `old` is no longer this nautilus's chest.
    fn has_inventory_changed(&self, old: &ContainerRef) -> bool {
        ContainerRef::from(&self.abstract_nautilus_base().inventory()).container_id()
            != old.container_id()
    }

    /// Vanilla `openCustomInventoryScreen`: a tame nautilus opens its inventory to the
    /// player riding it, or to anyone while nobody does.
    fn nautilus_open_custom_inventory_screen(&self, player: &Player) {
        if (!self.is_vehicle() || self.has_passenger(player))
            && self.is_tame()
            && let Some(nautilus) = self
                .level()
                .and_then(|world| world.get_entity_by_id(self.id()))
        {
            open_nautilus_inventory(player, &nautilus);
        }
    }

    /// Vanilla `mobInteract`: babies are fed like other animals; a sneaking owner opens
    /// its inventory; fish tame or heal it; held items act on it; otherwise a tame
    /// nautilus carries the player.
    fn nautilus_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if AgeableMob::is_baby(self) {
            return Animal::mob_interact_animal(self, player, hand);
        }
        if self.is_tame() && player.is_secondary_use_active() {
            self.nautilus_open_custom_inventory_screen(player);
            return InteractionResult::Success;
        }

        let item_stack = player.inventory.lock().get_item_in_hand(hand).clone();
        if !item_stack.is_empty() {
            let is_food = self.is_nautilus_food(&item_stack);
            if !self.is_tame() && is_food {
                Mob::use_player_item(self, player, hand);
                self.try_to_tame(player);
                return InteractionResult::SuccessServer;
            }
            if is_food && self.get_health() < self.get_max_health() {
                self.feed(
                    player,
                    hand,
                    &item_stack,
                    FEED_HEALING_FACTOR,
                    FEED_DEFAULT_HEAL,
                );
                return InteractionResult::Success;
            }
            let result = self.interact_with_held_item(player, hand);
            if result.consumes_action() {
                return result;
            }
        }

        let holds_food = {
            let inventory = player.inventory.lock();
            self.is_nautilus_food(inventory.get_item_in_hand(hand))
        };
        if self.is_tame() && !player.is_secondary_use_active() && !holds_food {
            self.do_player_ride(player);
            return InteractionResult::Success;
        }
        Animal::mob_interact_animal(self, player, hand)
    }

    /// Vanilla `ItemStack.interactLivingEntity`: equips a held saddle or armor, or lets the
    /// item act on the nautilus.
    fn interact_with_held_item(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let result = LivingEntity::interact_living_entity_with_equippable(self, player, hand);
        if result != InteractionResult::Pass {
            return result;
        }
        let mut inventory = player.inventory.lock();
        let item_stack = inventory.get_item_in_hand_mut(hand);
        let Some(living) = self.as_living_entity() else {
            return InteractionResult::Pass;
        };
        ITEM_BEHAVIORS
            .get_behavior(item_stack.item())
            .interact_living_entity(item_stack, player, living, hand)
    }

    /// Vanilla `tryToTame`: one feeding in three tames it.
    fn try_to_tame(&self, player: &Player) {
        if rand::random_range(0..TAMING_CHANCE_BOUND) == 0 {
            self.tame(player);
            self.mob_base().navigation().lock().stop();
            self.broadcast_entity_event(EntityStatus::TamingSucceeded);
        } else {
            self.broadcast_entity_event(EntityStatus::TamingFailed);
        }
        self.play_eating_sound();
    }

    /// Vanilla `hurtServer`: gets angry at a living attacker.
    fn nautilus_after_hurt(&self, world: &World, source: &DamageSource) {
        if let Some(attacker) = source.causing_entity()
            && let Some(attacker) = attacker.as_living_entity()
            && let Some(body) = self.as_living_entity()
        {
            NautilusAi::set_anger_target(world, body, attacker);
        }
    }

    /// Vanilla `getEquipSound`: saddles have their own sounds, underwater and in air.
    fn nautilus_equip_sound(
        &self,
        slot: EquipmentSlot,
        stack: &ItemStack,
    ) -> Option<SoundEventRef> {
        if slot == EquipmentSlot::Saddle {
            return Some(if self.is_under_water() {
                &sound_events::ITEM_NAUTILUS_SADDLE_UNDERWATER_EQUIP
            } else {
                &sound_events::ITEM_NAUTILUS_SADDLE_EQUIP
            });
        }
        let equippable = stack.get_equippable()?;
        (slot == equippable.slot)
            .then(|| equippable.equip_sound.registry_ref())
            .flatten()
    }

    /// Vanilla `isMobControlled`.
    fn is_mob_controlled(&self) -> bool {
        self.first_passenger()
            .is_some_and(|passenger| passenger.as_mob().is_some())
    }

    /// Vanilla `isAggravated`: angry at someone or attacking.
    fn is_aggravated(&self) -> bool {
        let brain = self.living_base().brain();
        brain.has_memory_value(&memory::ANGRY_AT) || brain.has_memory_value(&memory::ATTACK_TARGET)
    }
}
